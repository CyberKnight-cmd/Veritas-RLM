//! Prompt text. SYSTEM_ROOT and the tool schemas must stay byte-identical across calls (RT-R1).
use engine::Page;

pub const SYSTEM_ROOT: &str = "You answer questions about a large document collection by calling tools. \
You never see documents directly; use hybrid_search for concepts, lexical_scan for exact numbers, clause ids \
and exception words (unless, except, notwithstanding), and facts_lookup for ledger facts. Then call \
sub_llm_batch with at most 4 tasks of at most 3 page_ids each to extract the facts needed, choosing pages \
from more than one document when the question compares documents. Call answer when you have enough. \
Use only page_ids returned by tools.";

pub const SUBTASK: &str = "You extract facts from document pages. Use only the pages given. Output at most 3 \
facts, the ones most relevant to the instruction, each as one short sentence with the page_id it came from. \
Name the company, the period and the line item, and keep exact numbers, units, dates and qualifiers (unless, \
except, notwithstanding, subject to). If nothing is relevant, return an empty list.";

pub const SYNTHESIS: &str = "Answer the question using only the facts and page excerpts given. Never do arithmetic \
yourself: write every calculation as {= expression} using the figures as numbers, e.g. {= 4200 - 3800} or \
{= 6560 / 8213 * 100}, and it will be computed exactly. The first claim is the direct answer; write at most 3 \
claims in total. Write one JSON object per line and \
nothing else: {\"text\": \"<one atomic claim>\", \"page_ids\": [\"<page_id>\"]}. Cite only page_ids that appear \
next to the facts you used. Keep exact numbers, units, dates and qualifiers. Mention any disagreement between \
documents as its own claim citing both pages.";

/// Canonical page rendering (RT-R2).
/// Per-page cap so 3 pages fit one 4,096-token llama-server slot (10-K table pages run ~2k tokens).
pub const MAX_PAGE_CHARS: usize = 3_000;

/// Window of up to `max_chars` of `body` with the most distinct `focus` terms; the page start when nothing matches.
pub fn focus_window(body: &str, focus: &str, max_chars: usize) -> String {
    if body.chars().count() <= max_chars {
        return body.to_string();
    }
    let terms: Vec<String> = focus.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(|w| w.to_lowercase()).collect();
    let re = (!terms.is_empty())
        .then(|| regex::Regex::new(&format!("(?i){}", terms.iter().map(|t| regex::escape(t)).collect::<Vec<_>>().join("|"))).ok())
        .flatten();
    let hits: Vec<(usize, String)> = re.map_or(Vec::new(), |r| r.find_iter(body).take(500).map(|m| (m.start(), m.as_str().to_lowercase())).collect());
    let half = max_chars / 2;
    let best = hits
        .iter()
        .map(|&(pos, _)| {
            let near: std::collections::HashSet<&str> = hits.iter().filter(|(q, _)| q.abs_diff(pos) <= half).map(|(_, t)| t.as_str()).collect();
            (near.len(), pos)
        })
        .max_by_key(|&(n, pos)| (n, std::cmp::Reverse(pos)));
    match best {
        Some((_, pos)) => engine::lexical::snippet(body, pos, half),
        None => body.chars().take(max_chars).collect(),
    }
}

pub fn render_pages(pages: &[Page], focus: &str) -> String {
    pages.iter().map(|p| format!("<page id=\"{}\">\n{}\n</page>\n", p.page_id, focus_window(&p.body(), focus, MAX_PAGE_CHARS))).collect()
}
