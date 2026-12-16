//! Which lines of a page a claim or ledger quote points at, for the page viewer.

const STOP: &[&str] = &["that", "this", "with", "from", "were", "have", "which", "their", "than", "fiscal", "year", "total", "company"];
const MAX_LINES: usize = 3;

/// Lowercased words (4+ letters) and numbers with thousands separators dropped, so "$1,749" matches "1749".
fn terms(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace(',', "")
        .split(|c: char| !c.is_alphanumeric() && c != '.')
        .map(|t| t.trim_matches('.'))
        .filter(|t| t.chars().any(|c| c.is_ascii_digit()) || (t.len() >= 4 && !STOP.contains(t)))
        .map(String::from)
        .collect()
}

/// Up to three line indexes of `text` sharing the most terms with `needle` (numbers count triple), in page order.
pub fn best_lines(text: &str, needle: &str) -> Vec<usize> {
    let mut want = terms(needle);
    want.sort();
    want.dedup();
    let mut scored: Vec<(usize, usize)> = text
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let have = terms(l);
            let s = want.iter().filter(|w| have.contains(w)).map(|w| if w.chars().any(|c| c.is_ascii_digit()) { 3 } else { 1 }).sum();
            (i, s)
        })
        .collect();
    let top = scored.iter().map(|&(_, s)| s).max().unwrap_or(0);
    if top < 2 {
        return Vec::new();
    }
    scored.retain(|&(_, s)| s * 10 >= top * 6);
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out: Vec<usize> = scored.into_iter().take(MAX_LINES).map(|(i, _)| i).collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::best_lines;

    const PAGE: &str = "Consolidated Statement of Cash Flows\nNet income 5,777 5,921\nPurchases of property, plant and equipment (1,749) (1,603)\nProceeds from sale of businesses 3,500\nOther 12";

    #[test]
    fn finds_the_line_with_the_cited_number() {
        assert_eq!(best_lines(PAGE, "3M spent $1,749 million on purchases of property, plant and equipment in FY2022"), vec![2]);
    }

    #[test]
    fn unformatted_numbers_match_formatted_ones() {
        assert_eq!(best_lines(PAGE, "Net income was 5777"), vec![1]);
    }

    #[test]
    fn no_overlap_highlights_nothing() {
        assert!(best_lines(PAGE, "The weather was mild").is_empty());
    }

    #[test]
    fn at_most_three_lines() {
        let page = "revenue grew 10\n".repeat(6);
        assert_eq!(best_lines(&page, "revenue grew 10").len(), 3);
    }
}
