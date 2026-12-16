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

pub const CONTRADICTION: &str = "The pages below come from different documents. Find statements that disagree \
about the same thing: different numbers or dates for the same metric and period, or conflicting rules or \
exceptions. Report each disagreement with both claims and their page_ids. Report nothing if they agree.";

pub const SYNTHESIS: &str = "Answer the question using only the facts given. Write one JSON object per line and \
nothing else: {\"text\": \"<one atomic claim>\", \"page_ids\": [\"<page_id>\"]}. Cite only page_ids that appear \
next to the facts you used. Keep exact numbers, units, dates and qualifiers. Mention any disagreement between \
documents as its own claim citing both pages.";

/// Canonical page rendering (RT-R2).
/// Per-page cap so 3 pages fit one 4,096-token llama-server slot (10-K table pages run ~2k tokens).
pub const MAX_PAGE_CHARS: usize = 3_000;

/// Window of `body` with the most distinct `focus` terms; the page start when nothing matches.
fn focus_window(body: &str, focus: &str) -> String {
    if body.chars().count() <= MAX_PAGE_CHARS {
        return body.to_string();
    }
    let terms: Vec<String> = focus.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(|w| w.to_lowercase()).collect();
    let re = (!terms.is_empty())
        .then(|| regex::Regex::new(&format!("(?i){}", terms.iter().map(|t| regex::escape(t)).collect::<Vec<_>>().join("|"))).ok())
        .flatten();
    let hits: Vec<(usize, String)> = re.map_or(Vec::new(), |r| r.find_iter(body).take(500).map(|m| (m.start(), m.as_str().to_lowercase())).collect());
    let half = MAX_PAGE_CHARS / 2;
    let best = hits
        .iter()
        .map(|&(pos, _)| {
            let near: std::collections::HashSet<&str> = hits.iter().filter(|(q, _)| q.abs_diff(pos) <= half).map(|(_, t)| t.as_str()).collect();
            (near.len(), pos)
        })
        .max_by_key(|&(n, pos)| (n, std::cmp::Reverse(pos)));
    match best {
        Some((_, pos)) => engine::lexical::snippet(body, pos, half),
        None => body.chars().take(MAX_PAGE_CHARS).collect(),
    }
}

pub fn render_pages(pages: &[Page], focus: &str) -> String {
    pages.iter().map(|p| format!("<page id=\"{}\">\n{}\n</page>\n", p.page_id, focus_window(&p.body(), focus))).collect()
}
