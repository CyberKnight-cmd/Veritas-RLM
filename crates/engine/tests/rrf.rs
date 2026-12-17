use engine::{rrf, rrf_weighted};

fn l(v: &[&str]) -> Vec<(String, f32)> {
    v.iter().map(|s| (s.to_string(), 0.0)).collect()
}

#[test]
fn rrf_scores_are_reciprocal() {
    let r = rrf(&[l(&["d:p1", "d:p2"]), l(&["d:p2", "e:p3"])], 60.0, 10, 10);
    assert_eq!(r[0].0, "d:p2");
    assert!((r[0].1 - (1.0 / 61.0 + 1.0 / 62.0)).abs() < 1e-6);
    assert_eq!(r[0].2, 0b11);
}

#[test]
fn rrf_respects_per_doc_cap() {
    let r = rrf(&[l(&["d1:p1", "d1:p2", "d1:p3", "d1:p4", "d1:p5", "d2:p1"])], 60.0, 2, 10);
    assert_eq!(r.iter().filter(|h| h.0.starts_with("d1:")).count(), 2);
    assert!(r.iter().any(|h| h.0 == "d2:p1"));
}

#[test]
fn rrf_weights_favour_the_heavier_list() {
    // "a:p1" tops the light list only, "b:p1" tops the heavy list only: weight decides.
    let r = rrf_weighted(&[l(&["a:p1", "c:p1"]), l(&["b:p1", "c:p2"])], &[1.0, 3.0], 60.0, 10, 10);
    assert_eq!(r[0].0, "b:p1");
}
