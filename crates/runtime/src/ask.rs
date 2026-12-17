//! One question end to end under a hard deadline (FR-RT-1…7, SRS §5.3).
use crate::answer::{Answer, Claim, Conflict, ConflictType, Status, Timings, Verdict};
use crate::deadline::{within, Budget, BudgetCfg};
use crate::events::Event;
use crate::llm::{ChatRequest, LlmClient, Message, ToolCall};
use crate::subtask::{default_plan, reading_order, sub_llm_batch, Extracted, SubTask, MAX_TASKS};
use crate::synth::synthesize;
use crate::tools::{dispatch, tool_schemas};
use crate::verify::Verifier;
use crate::prompts;
use engine::{Engine, Hit};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

const ROOT_MAX_TOKENS: u32 = 150;
const SUB_BUDGET: Duration = Duration::from_secs(7);
const VERIFY_BATCH: usize = 8;
const VERIFY_WAIT: Duration = Duration::from_millis(200);
const LEDGER_FACTS: usize = 20;
const LEDGER_PAGES: usize = 3;
const SEARCH_HITS: usize = 20;

/// The first `n` distinct pages of the plan, read directly. Never limited by the slot count: slots bound
/// parallel extraction calls, which direct reading does not make (slots 4 -> 2 once cut 8 pages to 6).
fn direct_ids(tasks: &[SubTask], n: usize) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    tasks.iter().flat_map(|t| t.page_ids.iter().cloned()).filter(|id| seen.insert(id.clone())).take(n).collect()
}

/// Hits allowed per document: 4 keeps one filing from crowding out the rest, but a set of one or two
/// documents must still fill the reading list.
fn per_doc_cap(docs: usize) -> usize {
    4.max(SEARCH_HITS.div_ceil(docs.max(1)))
}

/// One ledger row as a fact line for the planner and synthesis.
fn ledger_line(f: &engine::Fact) -> String {
    let num = match (f.value_num, f.unit.as_deref()) {
        (Some(v), Some(u)) => format!(" (= {v} {u})"),
        _ => String::new(),
    };
    format!("{} | {} | {} | {}{num}", f.entity, f.metric, f.period.as_deref().unwrap_or("-"), f.value)
}

#[derive(Debug, Clone)]
pub struct RuntimeCfg {
    pub slots: usize,
    pub tau: f32,
    pub budget: BudgetCfg,
    pub decode_tok_s: f32,
    /// Root planner tool-calling turns; 0 skips the planner and uses the default plan (ledger pages + hybrid hits).
    pub root_turns: usize,
    /// > 0: synthesis reads focus windows of this many planned pages directly, with no extraction calls
    /// (eval v2→v3: parallel micro-fact extraction hit its 7 s cap and lost the evidence).
    pub direct_pages: usize,
}

/// Page excerpt size in direct-read mode: 8 excerpts + ledger rows fit one 8,192-token slot.
const DIRECT_CHARS: usize = 2_000;

impl Default for RuntimeCfg {
    fn default() -> Self {
        RuntimeCfg { slots: 4, tau: crate::verify::DEFAULT_TAU, budget: BudgetCfg::default(), decode_tok_s: 45.0, root_turns: 2, direct_pages: 0 }
    }
}

pub struct Ctx {
    pub engine: Arc<Engine>,
    pub llm: LlmClient,
    pub verifier: Option<Arc<Verifier>>,
    pub cfg: RuntimeCfg,
}

fn ms(d: Duration) -> u64 {
    d.as_millis() as u64
}

fn parse_tasks(call: &ToolCall) -> Option<Vec<SubTask>> {
    let tasks: Vec<SubTask> = call.arguments["tasks"]
        .as_array()?
        .iter()
        .filter_map(|t| {
            let ids: Vec<String> = t["page_ids"].as_array()?.iter().filter_map(|s| s.as_str().map(str::to_string)).collect();
            Some(SubTask { instruction: t["instruction"].as_str()?.to_string(), page_ids: ids })
        })
        .filter(|t| !t.page_ids.is_empty())
        .collect();
    (!tasks.is_empty()).then_some(tasks)
}

enum Plan {
    Tasks(Vec<SubTask>),
    Fallback,
    Failed(String),
}

pub async fn ask(ctx: &Ctx, question: &str, deadline: Duration, tx: mpsc::Sender<Event>) -> Answer {
    let start = Instant::now();
    let b = Budget::new(start, deadline, &ctx.cfg.budget);
    let emit = |e: Event| {
        let tx = tx.clone();
        async move {
            let _ = tx.send(e).await;
        }
    };
    emit(Event::Started).await;

    let mut t = Timings::default();
    let mut trace = Vec::new();
    let mut hits: Vec<Hit> = Vec::new();
    let mut cut = false;
    let answer = |status, claims, conflicts, t: Timings, trace| Answer {
        question: question.to_string(),
        deadline_ms: ms(deadline),
        elapsed_ms: ms(start.elapsed()),
        status,
        claims,
        conflicts,
        timings_ms: t,
        trace,
    };

    // 0. Ledger first: rows extracted offline from every page, filtered by the entities and years the question names.
    let t0 = std::time::Instant::now();
    let ledger = ctx.engine.ledger_search(question, LEDGER_FACTS).unwrap_or_default();
    let entry = crate::answer::TraceEntry {
        tool: "ledger".into(),
        args: serde_json::json!({"question": question, "limit": LEDGER_FACTS}),
        elapsed_ms: ms(t0.elapsed()),
        result_count: ledger.len(),
    };
    t.engine += entry.elapsed_ms;
    let mut ledger_pages: Vec<String> = ledger.iter().map(|f| f.page_id.clone()).collect();
    ledger_pages.dedup();
    emit(Event::Tool(entry.clone())).await;
    emit(Event::Hits { page_ids: ledger_pages.clone() }).await;
    trace.push(entry);
    let ledger_facts: Vec<Extracted> = ledger.iter().map(|f| Extracted { text: ledger_line(f), page_id: f.page_id.clone() }).collect();

    // 1. Root planning: ≤ 2 tool-calling turns, stopped at t_stop_plan.
    let user = if ledger.is_empty() {
        question.to_string()
    } else {
        let rows: String = ledger.iter().map(|f| format!("[{}] {}\n", f.page_id, ledger_line(f))).collect();
        format!("{question}\n\nLedger rows already found:\n{rows}")
    };
    let mut msgs = vec![Message::system(prompts::SYSTEM_ROOT), Message::user(user)];
    let mut plan = Plan::Fallback;
    for _ in 0..ctx.cfg.root_turns {
        if Instant::now() >= b.t_stop_plan {
            cut = true;
            break;
        }
        let req = ChatRequest { messages: msgs.clone(), tools: Some(tool_schemas()), response_format: None, max_tokens: ROOT_MAX_TOKENS };
        let t0 = Instant::now();
        let r = within(b.t_stop_plan, ctx.llm.chat(&req)).await;
        t.plan += ms(t0.elapsed());
        let r = match r {
            None => {
                cut = true;
                break;
            }
            Some(Err(e)) => {
                plan = Plan::Failed(format!("llm: {e}"));
                break;
            }
            Some(Ok(r)) => r,
        };
        if r.tool_calls.is_empty() {
            break;
        }
        let mut done = false;
        let mut results = Vec::new();
        for call in &r.tool_calls {
            match call.name.as_str() {
                "sub_llm_batch" => {
                    if let Some(tasks) = parse_tasks(call) {
                        plan = Plan::Tasks(tasks);
                    }
                    done = true;
                }
                "answer" => done = true,
                _ => match dispatch(&ctx.engine, call) {
                    Ok((text, entry, ids)) => {
                        t.engine += entry.elapsed_ms;
                        emit(Event::Tool(entry.clone())).await;
                        emit(Event::Hits { page_ids: ids.clone() }).await;
                        trace.push(entry);
                        hits.extend(ids.into_iter().map(|id| Hit {
                            doc_id: engine::lexical::doc_of(&id).to_string(),
                            page_id: id,
                            snippet: String::new(),
                            score: 0.0,
                            source: engine::HitSource::Both,
                        }));
                        results.push((call.id.clone(), text));
                    }
                    Err(_) => done = true, // invalid call → default plan
                },
            }
        }
        if done {
            break;
        }
        msgs.push(Message::assistant_tools(r.tool_calls.clone()));
        msgs.extend(results.into_iter().map(|(id, text)| Message::tool(&id, text)));
    }

    if let Plan::Failed(message) = plan {
        emit(Event::Error { message }).await;
        let a = answer(Status::Error, Vec::new(), Vec::new(), t, trace);
        emit(Event::Done(a.clone())).await;
        return a;
    }

    // 2. Default plan when the model did not produce a usable sub_llm_batch.
    let mut tasks = match plan {
        Plan::Tasks(tasks) => tasks,
        _ => {
            let t0 = std::time::Instant::now();
            let cap = per_doc_cap(ctx.engine.doc_count());
            let found = ctx.engine.hybrid_search(question, SEARCH_HITS, cap).unwrap_or_default();
            let entry = crate::answer::TraceEntry {
                tool: "hybrid_search".into(),
                args: serde_json::json!({"query": question, "top_k": SEARCH_HITS, "per_doc_cap": cap}),
                elapsed_ms: ms(t0.elapsed()),
                result_count: found.len(),
            };
            t.engine += entry.elapsed_ms;
            emit(Event::Tool(entry.clone())).await;
            emit(Event::Hits { page_ids: found.iter().map(|h| h.page_id.clone()).collect() }).await;
            trace.push(entry);
            hits.extend(found.iter().cloned());
            // A few ledger pages interleaved with the search hits (v3 eval: ledger pages alone crowded out the gold page).
            let ranked = reading_order(&ledger_pages, &found, LEDGER_PAGES);
            default_plan(&ranked, question)
        }
    };

    // 3. Read the planned pages, directly or through parallel extraction within the slot count. Contradictions come
    // from the ledger, computed offline across every filing; the runtime LLM diff it replaces was the 7 s straggler.
    let conflicts: Vec<Conflict> = ctx
        .engine
        .ledger_conflicts(&ledger)
        .unwrap_or_default()
        .into_iter()
        .map(|(a, b)| Conflict {
            claim_a: ledger_line(&a),
            page_a: a.page_id.clone(),
            claim_b: ledger_line(&b),
            page_b: b.page_id.clone(),
            conflict_type: ConflictType::ValueMismatch,
        })
        .collect();
    let until = (Instant::now() + SUB_BUDGET).min(b.t_stop_plan);
    if Instant::now() >= until {
        cut = true;
    }
    let t0 = Instant::now();
    let store = ctx.engine.store();
    let sub_facts = if ctx.cfg.direct_pages > 0 {
        direct_ids(&tasks, ctx.cfg.direct_pages)
            .iter()
            .filter_map(|id| store.get(id))
            .map(|p| Extracted { text: prompts::focus_window(&p.body(), question, DIRECT_CHARS), page_id: p.page_id })
            .collect()
    } else {
        tasks.truncate(ctx.cfg.slots.min(MAX_TASKS));
        sub_llm_batch(&ctx.llm, store, tasks, until).await
    };
    t.sub_llm = ms(t0.elapsed());
    let facts: Vec<Extracted> = ledger_facts.into_iter().chain(sub_facts).collect();
    if Instant::now() >= until && until == b.t_stop_plan {
        cut = true;
    }

    // 4. Streamed synthesis, verified as claims arrive.
    let (ctx_tx, mut claim_rx) = mpsc::unbounded_channel::<(usize, Claim)>();
    let verifier = ctx.verifier.clone();
    let engine = ctx.engine.clone();
    let vtx = tx.clone();
    let mut verify_task = tokio::spawn(async move {
        let mut out: Vec<(usize, Verdict, f32)> = Vec::new();
        let mut busy = Duration::ZERO;
        while let Some(first) = claim_rx.recv().await {
            let mut batch = vec![first];
            let wait_until = Instant::now() + VERIFY_WAIT;
            while batch.len() < VERIFY_BATCH {
                match within(wait_until, claim_rx.recv()).await {
                    Some(Some(c)) => batch.push(c),
                    _ => break,
                }
            }
            let t0 = Instant::now();
            let scored: Vec<(usize, Verdict, f32)> = match &verifier {
                Some(v) => {
                    let (v, engine) = (v.clone(), engine.clone());
                    let mut claims: Vec<Claim> = batch.iter().map(|(_, c)| c.clone()).collect();
                    let idx: Vec<usize> = batch.iter().map(|(i, _)| *i).collect();
                    tokio::task::spawn_blocking(move || v.verify(&engine, &mut claims).map(|_| claims))
                        .await
                        .ok()
                        .and_then(|r| r.map_err(|e| eprintln!("verifier: {e:#}")).ok())
                        .map(|cs| idx.into_iter().zip(cs).map(|(i, c)| (i, c.verdict.unwrap_or(Verdict::Unverified), c.score.unwrap_or(0.0))).collect())
                        .unwrap_or_else(|| batch.iter().map(|(i, _)| (*i, Verdict::Unverified, 0.0)).collect())
                }
                None => batch.iter().map(|(i, _)| (*i, Verdict::Unverified, 0.0)).collect(),
            };
            busy += t0.elapsed();
            for &(index, verdict, score) in &scored {
                let _ = vtx.send(Event::Verdict { index, verdict, score }).await;
            }
            out.extend(scored);
        }
        (out, busy)
    });

    let t0 = Instant::now();
    let mut n = 0usize;
    let mut claims = synthesize(&ctx.llm, question, &facts, &b, ctx.cfg.decode_tok_s, |c| {
        // Claim goes out before it is queued for verification, so its verdict always follows it.
        let _ = tx.try_send(Event::Claim(c.clone()));
        let _ = ctx_tx.send((n, c));
        n += 1;
    })
    .await;
    t.synthesis = ms(t0.elapsed());
    if Instant::now() >= b.t_cut {
        cut = true;
    }
    drop(ctx_tx);

    // 5. Collect verdicts until the deadline; anything unscored stays unverified.
    let verdicts = within(b.deadline, &mut verify_task).await;
    // A verifier still running at the deadline (slow CPU fallback) must not hold the event stream open.
    verify_task.abort();
    match verdicts {
        Some(Ok((scored, busy))) => {
            t.verify = ms(busy);
            for (i, verdict, score) in scored {
                if let Some(c) = claims.get_mut(i) {
                    c.verdict = Some(verdict);
                    c.score = Some(score);
                }
            }
        }
        _ => cut = true,
    }
    for c in &mut claims {
        c.verdict.get_or_insert(Verdict::Unverified);
    }

    let a = answer(if cut { Status::DeadlineCut } else { Status::Complete }, claims, conflicts, t, trace);
    emit(Event::Done(a.clone())).await;
    a
}

#[cfg(test)]
mod tests {
    use crate::subtask::SubTask;

    #[test]
    fn direct_reading_takes_every_planned_page_up_to_the_setting() {
        let task = |ids: &[&str]| SubTask { instruction: String::new(), page_ids: ids.iter().map(|s| s.to_string()).collect() };
        let plan = [task(&["a:p1", "a:p2", "a:p3"]), task(&["a:p4", "a:p2", "a:p5"]), task(&["a:p6", "a:p7", "a:p8"]), task(&["a:p9"])];
        assert_eq!(super::direct_ids(&plan, 8), ["a:p1", "a:p2", "a:p3", "a:p4", "a:p5", "a:p6", "a:p7", "a:p8"]);
    }

    #[test]
    fn a_single_document_is_not_capped_below_the_reading_list() {
        assert_eq!(super::per_doc_cap(1), 20);
        assert_eq!(super::per_doc_cap(2), 10);
        assert_eq!(super::per_doc_cap(84), 4, "many documents: no filing crowds out the rest");
    }
}
