//! Reciprocal Rank Fusion with a per-document cap (ENG-R4).
use crate::lexical::doc_of;
use crate::types::PageId;
use std::collections::HashMap;

/// Returns `(page_id, fused score, bitmask of the lists it appeared in)`, best first.
pub fn rrf(lists: &[Vec<(PageId, f32)>], k: f32, per_doc_cap: usize, top_k: usize) -> Vec<(PageId, f32, usize)> {
    rrf_weighted(lists, &[], k, per_doc_cap, top_k)
}

/// RRF where list `i` contributes `weights[i] / (k + rank)`; missing weights count as 1.
pub fn rrf_weighted(lists: &[Vec<(PageId, f32)>], weights: &[f32], k: f32, per_doc_cap: usize, top_k: usize) -> Vec<(PageId, f32, usize)> {
    let mut acc: HashMap<&str, (f32, usize)> = HashMap::new();
    for (li, list) in lists.iter().enumerate() {
        let w = weights.get(li).copied().unwrap_or(1.0);
        for (rank, (id, _)) in list.iter().enumerate() {
            let e = acc.entry(id).or_default();
            e.0 += w / (k + rank as f32 + 1.0);
            e.1 |= 1 << li;
        }
    }
    let mut v: Vec<_> = acc.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(b.0)));
    let mut per_doc: HashMap<&str, usize> = HashMap::new();
    v.into_iter()
        .filter(|(id, _)| {
            let n = per_doc.entry(doc_of(id)).or_default();
            *n += 1;
            *n <= per_doc_cap
        })
        .take(top_k)
        .map(|(id, (s, m))| (id.to_string(), s, m))
        .collect()
}
