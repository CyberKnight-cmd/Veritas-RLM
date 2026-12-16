//! Streamed synthesis of cited claims, cut at `t_cut` (FR-RT-4, RT-R4, RT-R5).
use crate::answer::Claim;
use crate::deadline::{within, Budget};
use crate::llm::{ChatRequest, LlmClient, Message};
use crate::prompts;
use crate::subtask::Extracted;
use futures::StreamExt;
use std::collections::HashSet;

const MAX_TOKENS: f32 = 400.0;

fn parse(line: &str, allowed: &HashSet<&str>) -> Option<Claim> {
    let c: Claim = serde_json::from_str(line.trim()).ok()?;
    let ok = !c.text.trim().is_empty() && !c.page_ids.is_empty() && c.page_ids.iter().all(|p| allowed.contains(p.as_str()));
    ok.then(|| Claim::new(c.text, c.page_ids))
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
    let listing: String = facts.iter().map(|f| format!("[{}] {} — \"{}\"\n", f.page_id, f.text, f.quote)).collect();
    let max_tokens = (budget.left(budget.t_cut).as_secs_f32() * decode_tok_s).min(MAX_TOKENS).max(1.0) as u32;
    let req = ChatRequest {
        messages: vec![Message::system(prompts::SYNTHESIS), Message::user(format!("Question: {question}\n\nFacts:\n{listing}"))],
        tools: None,
        response_format: None,
        max_tokens,
    };
    let mut claims = Vec::new();
    let run = async {
        let Ok(mut stream) = llm.chat_stream(&req).await else { return };
        let mut buf = String::new();
        while let Some(Ok(delta)) = stream.next().await {
            buf.push_str(&delta);
            while let Some(i) = buf.find('\n') {
                let line: String = buf.drain(..=i).collect();
                if let Some(c) = parse(&line, &allowed) {
                    on_claim(c.clone());
                    claims.push(c);
                }
            }
        }
        if let Some(c) = parse(&buf, &allowed) {
            on_claim(c.clone());
            claims.push(c);
        }
    };
    within(budget.t_cut, run).await;
    claims
}
