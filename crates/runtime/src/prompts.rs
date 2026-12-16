//! Prompt text. SYSTEM_ROOT and the tool schemas must stay byte-identical across calls (RT-R1).
use engine::Page;

pub const SYSTEM_ROOT: &str = "You answer questions about a large document collection by calling tools. \
You never see documents directly; use hybrid_search for concepts, lexical_scan for exact numbers, clause ids \
and exception words (unless, except, notwithstanding), and facts_lookup for ledger facts. Then call \
sub_llm_batch with at most 4 tasks of at most 3 page_ids each to extract the facts needed, choosing pages \
from more than one document when the question compares documents. Call answer when you have enough. \
Use only page_ids returned by tools.";

pub const SUBTASK: &str = "You extract facts from document pages. Use only the pages given. For every fact \
relevant to the instruction, output its text, the page_id it came from, and a quote copied verbatim from that \
page. Keep exact numbers, units, dates and qualifiers (unless, except, notwithstanding, subject to). If nothing \
is relevant, return an empty list.";

pub const CONTRADICTION: &str = "The pages below come from different documents. Find statements that disagree \
about the same thing: different numbers or dates for the same metric and period, or conflicting rules or \
exceptions. Report each disagreement with both claims and their page_ids. Report nothing if they agree.";

pub const SYNTHESIS: &str = "Answer the question using only the facts given. Write one JSON object per line and \
nothing else: {\"text\": \"<one atomic claim>\", \"page_ids\": [\"<page_id>\"]}. Cite only page_ids that appear \
next to the facts you used. Keep exact numbers, units, dates and qualifiers. Mention any disagreement between \
documents as its own claim citing both pages.";

/// Canonical page rendering (RT-R2).
pub fn render_pages(pages: &[Page]) -> String {
    pages.iter().map(|p| format!("<page id=\"{}\">\n{}\n</page>\n", p.page_id, p.body())).collect()
}
