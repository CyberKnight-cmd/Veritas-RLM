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
    let allowed: HashSet<&str> = facts.iter().map(|f| f.page_id.as_str()).collect();
    let listing: String = facts.iter().map(|f| format!("[{}] {}\n", f.page_id, f.text)).collect();
    let max_tokens = (budget.left(budget.t_cut).as_secs_f32() * decode_tok_s).min(MAX_TOKENS).max(1.0) as u32;
    let req = ChatRequest {
        messages: vec![Message::system(prompts::SYNTHESIS), Message::user(format!("Question: {question}\n\nFacts:\n{listing}"))],
        tools: None,
        response_format: None,
        max_tokens,
    };
    let mut claims = Vec::new();
    let run = async {
        let mut stream = match llm.chat_stream(&req).await {
            Ok(s) => s,
            Err(e) => return eprintln!("synthesis: {e}"),
        };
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
