//! Streamed synthesis of cited claims, cut at `t_cut` (FR-RT-4, RT-R4, RT-R5).
use crate::answer::Claim;
use crate::deadline::{within, Budget};
use crate::llm::{ChatRequest, LlmClient, Message};
use crate::prompts;
use crate::subtask::Extracted;
use futures::StreamExt;
use std::collections::HashSet;

const MAX_TOKENS: f32 = 400.0;

/// Replaces each `{= expr}` with its exact value (≤ 2 decimals): the model picks the figures, code does the arithmetic.
/// None when an expression does not evaluate to a finite number.
pub fn compute_inline(text: &str) -> Option<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static NUM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"\{=\s*([^}]*)\}").expect("static regex"));
    let num = NUM.get_or_init(|| regex::Regex::new(r"\d+(\.\d+)?").expect("static regex"));
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in re.captures_iter(text) {
        let whole = m.get(0)?;
        // Every literal as a float, so 10 / 3 is not integer division.
        let raw = m[1].replace(',', "");
        let expr = num.replace_all(&raw, |c: &regex::Captures| {
            if c.get(1).is_some() { c[0].to_string() } else { format!("{}.0", &c[0]) }
        });
        let v = evalexpr::eval_number(&expr).ok().filter(|v| v.is_finite())?;
        let r = (v * 100.0).round() / 100.0;
        out.push_str(&text[last..whole.start()]);
        out.push_str(&if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") });
        last = whole.end();
    }
    out.push_str(&text[last..]);
    Some(out)
}

/// A cited id as read, or a bare page ("p5") mapped to the one read page it can mean ("attention:p5").
fn resolve(id: &str, allowed: &HashSet<&str>) -> Option<String> {
    if allowed.contains(id) {
        return Some(id.to_string());
    }
    let mut hits = allowed.iter().filter(|a| a.rsplit_once(':').is_some_and(|(_, page)| page == id));
    match (hits.next(), hits.next()) {
        (Some(only), None) => Some(only.to_string()),
        _ => None,
    }
}

/// `(prompt tokens, context size)` from llama-server's error for a prompt longer than a slot.
fn overflow(err: &str) -> Option<(usize, usize)> {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r#""n_prompt_tokens":(\d+),"n_ctx":(\d+)"#).expect("static"));
    let c = RE.captures(err)?;
    Some((c[1].parse().ok()?, c[2].parse().ok()?))
}

/// How many of `facts` (best first) to keep after `n_prompt` tokens overflowed an `n_ctx` slot: the lowest-ranked
/// go first until the text shrinks by the overflow, with room left for `out_tokens` of answer. At least one stays.
fn fitting(facts: &[Extracted], n_prompt: usize, n_ctx: usize, out_tokens: u32) -> usize {
    let total: usize = facts.iter().map(|f| f.text.len()).sum();
    let budget = total as f32 * (n_ctx.saturating_sub(out_tokens as usize) as f32 / n_prompt.max(1) as f32);
    let mut kept = 0usize;
    facts.iter().take_while(|f| { kept += f.text.len(); kept as f32 <= budget }).count().max(1)
}

fn request(question: &str, facts: &[Extracted], max_tokens: u32) -> ChatRequest {
    let listing: String = facts.iter().map(|f| format!("[{}] {}\n", f.page_id, f.text)).collect();
    ChatRequest {
        messages: vec![Message::system(prompts::SYNTHESIS), Message::user(format!("Question: {question}\n\nFacts:\n{listing}"))],
        tools: None,
        response_format: None,
        max_tokens,
    }
}

fn parse(line: &str, allowed: &HashSet<&str>) -> Option<Claim> {
    let c: Claim = serde_json::from_str(line.trim()).ok()?;
    let ids: Vec<String> = c.page_ids.iter().map(|p| resolve(p, allowed)).collect::<Option<_>>()?;
    (!c.text.trim().is_empty() && !ids.is_empty()).then_some(())?;
    Some(Claim::new(compute_inline(&c.text)?, ids))
}

pub async fn synthesize(
    llm: &LlmClient,
    question: &str,
    facts: &[Extracted],
    budget: &Budget,
    decode_tok_s: f32,
    mut on_claim: impl FnMut(Claim),
) -> Vec<Claim> {
    let max_tokens = (budget.left(budget.t_cut).as_secs_f32() * decode_tok_s).min(MAX_TOKENS).max(1.0) as u32;
    let mut claims = Vec::new();
    let run = async {
        // Dense table pages can tokenize past a slot; drop the lowest-ranked pages and retry rather than answer nothing.
        let mut n = facts.len();
        let mut stream = loop {
            match llm.chat_stream(&request(question, &facts[..n], max_tokens)).await {
                Ok(s) => break s,
                Err(e) => match overflow(&e.to_string()) {
                    Some((prompt, ctx)) if n > 1 => {
                        n = fitting(&facts[..n], prompt, ctx, max_tokens).min(n - 1);
                        eprintln!("synthesis: prompt of {prompt} tokens over the {ctx}-token slot; retrying with {n} of {} excerpts", facts.len());
                    }
                    _ => return eprintln!("synthesis: {e}"),
                },
            }
        };
        let allowed: HashSet<&str> = facts[..n].iter().map(|f| f.page_id.as_str()).collect();
        let (mut said, mut repeats) = (HashSet::new(), 0);
        // Small models sometimes loop on one sentence: keep the first, and stop once it repeats twice running.
        let mut accept = |c: Claim| {
            if said.insert(c.text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()) {
                repeats = 0;
                on_claim(c.clone());
                claims.push(c);
            } else {
                repeats += 1;
            }
            repeats >= 2
        };
        let mut buf = String::new();
        while let Some(Ok(delta)) = stream.next().await {
            buf.push_str(&delta);
            while let Some(i) = buf.find('\n') {
                let line: String = buf.drain(..=i).collect();
                if parse(&line, &allowed).is_some_and(&mut accept) {
                    return;
                }
            }
        }
        if let Some(c) = parse(&buf, &allowed) {
            accept(c);
        }
    };
    within(budget.t_cut, run).await;
    claims
}

#[cfg(test)]
mod tests {
    use super::parse;
    use std::collections::HashSet;

    fn ex(page: &str, chars: usize) -> super::Extracted {
        super::Extracted { text: "x".repeat(chars), page_id: page.into() }
    }

    #[test]
    fn a_context_overflow_error_is_recognised() {
        let e = r#"failed to deserialize api response: content:{"error":{"code":400,"message":"request (8532 tokens) exceeds the available context size (8192 tokens), try increasing it","type":"exceed_context_size_error","n_prompt_tokens":8532,"n_ctx":8192}}"#;
        assert_eq!(super::overflow(e), Some((8532, 8192)));
        assert_eq!(super::overflow("connection refused"), None);
    }

    #[test]
    fn an_overflowing_prompt_drops_its_lowest_ranked_pages_until_it_fits() {
        let facts: Vec<_> = (1..=8).map(|i| ex(&format!("a:p{i}"), 3000)).collect();
        let n = super::fitting(&facts, 8532, 8192, 400);
        assert!((1..8).contains(&n), "{n}");
        let kept: usize = facts[..n].iter().map(|f| f.text.len()).sum();
        assert!(kept as f32 <= 24_000.0 * (8192.0 - 400.0) / 8532.0, "kept {kept} chars");
        assert_eq!(super::fitting(&facts[..1], 9000, 8192, 400), 1, "always keeps the best page");
    }

    #[test]
    fn a_bare_page_number_resolves_to_the_one_document_that_has_it() {
        // Seen live: a document named "attention" made the model cite "p5" for "attention:p5".
        let allowed: HashSet<&str> = ["attention:p5", "attention:p9"].into();
        let c = parse(r#"{"text": "The base model uses 8 heads.", "page_ids": ["p5"]}"#, &allowed).expect("resolved");
        assert_eq!(c.page_ids, ["attention:p5"]);
    }

    #[test]
    fn an_ambiguous_or_unknown_page_is_still_rejected() {
        let allowed: HashSet<&str> = ["a:p5", "b:p5"].into();
        assert!(parse(r#"{"text": "x", "page_ids": ["p5"]}"#, &allowed).is_none(), "two documents have p5");
        assert!(parse(r#"{"text": "x", "page_ids": ["a:p7"]}"#, &allowed).is_none(), "never read");
    }
}
