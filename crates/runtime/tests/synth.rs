mod support;
use runtime::deadline::{Budget, BudgetCfg};
use runtime::llm::LlmClient;
use runtime::subtask::Extracted;
use runtime::synth::synthesize;
use std::time::Duration;
use support::*;
use tokio::time::Instant;

fn facts() -> Vec<Extracted> {
    vec![Extracted { text: "FY2023 revenue ₹1,250 crore".into(), page_id: "acme-ar-2023:p3".into() }]
}

#[tokio::test]
async fn synthesis_drops_unshown_citations_and_bad_lines() {
    let s = mock_llm(vec![stream(&[
        "{\"text\": \"Acme FY2023 revenue was ₹1,250 crore.\", \"page_ids\": [\"acme-ar-2023:p3\"]}\n",
        "{\"text\": \"Invented\", \"page_ids\": [\"other:p1\"]}\n",
        "{bad\n",
    ])])
    .await;
    let b = Budget::new(Instant::now(), Duration::from_secs(20), &BudgetCfg::default());
    let mut seen = 0;
    let claims = synthesize(&LlmClient::new(&s.uri()), "q", &facts(), &b, 45.0, |_| seen += 1).await;
    assert_eq!(claims.len(), 1);
    assert_eq!(seen, 1);
    assert_eq!(claims[0].page_ids, vec!["acme-ar-2023:p3"]);
}

#[tokio::test]
async fn synthesis_drops_repeated_claims() {
    let line = "{\"text\": \"Acme FY2023 revenue was ₹1,250 crore.\", \"page_ids\": [\"acme-ar-2023:p3\"]}\n";
    let again = "{\"text\": \" acme FY2023 revenue was ₹1,250 crore. \", \"page_ids\": [\"acme-ar-2023:p3\"]}\n";
    let s = mock_llm(vec![stream(&[line, again, line])]).await;
    let b = Budget::new(Instant::now(), Duration::from_secs(20), &BudgetCfg::default());
    let mut seen = 0;
    let claims = synthesize(&LlmClient::new(&s.uri()), "q", &facts(), &b, 45.0, |_| seen += 1).await;
    assert_eq!((claims.len(), seen), (1, 1), "a small model looping on one sentence must not repeat it in the answer");
}

#[tokio::test]
async fn synthesis_max_tokens_from_budget() {
    let s = mock_llm(vec![stream(&[""])]).await;
    let b = Budget::new(Instant::now(), Duration::from_secs(20), &BudgetCfg::default());
    synthesize(&LlmClient::new(&s.uri()), "q", &facts(), &b, 45.0, |_| {}).await;
    let mt = bodies(&s).await[0]["max_tokens"].as_u64().unwrap();
    assert!(mt > 0 && mt <= 400, "{mt}");
}

#[tokio::test]
async fn synthesis_stops_at_t_cut() {
    let s = mock_llm(vec![delayed(stream(&["{\"text\": \"late\", \"page_ids\": [\"acme-ar-2023:p3\"]}\n"]), Duration::from_secs(5))]).await;
    let t = Instant::now();
    let b = Budget::new(t, Duration::from_millis(1_800), &BudgetCfg::default()); // t_cut = +300 ms
    let claims = synthesize(&LlmClient::new(&s.uri()), "q", &facts(), &b, 45.0, |_| {}).await;
    assert!(claims.is_empty());
    assert!(t.elapsed() < Duration::from_millis(500));
}

#[tokio::test]
async fn synthesis_computes_inline_arithmetic() {
    // v3 eval: the 4B model found the right figures but computed 4,200 - 3,800 = 750.
    let s = mock_llm(vec![stream(&[
        "{\"text\": \"The facility rose by {= 4200 - 3800} million; payout ratio {= 6560 / 8213 * 100}%.\", \"page_ids\": [\"acme-ar-2023:p3\"]}\n",
        "{\"text\": \"Broken {= 4200 / } stays unverifiable.\", \"page_ids\": [\"acme-ar-2023:p3\"]}\n",
    ])])
    .await;
    let b = Budget::new(Instant::now(), Duration::from_secs(20), &BudgetCfg::default());
    let claims = synthesize(&LlmClient::new(&s.uri()), "q", &facts(), &b, 45.0, |_| {}).await;
    assert_eq!(claims[0].text, "The facility rose by 400 million; payout ratio 79.87%.");
    assert_eq!(claims.len(), 1, "a claim whose arithmetic does not parse is dropped, not shown with a raw formula");
}

#[test]
fn compute_inline_rounds_to_two_places() {
    assert_eq!(runtime::synth::compute_inline("{= 10 / 3} and {= 2 * 3}").as_deref(), Some("3.33 and 6"));
    assert_eq!(runtime::synth::compute_inline("no math").as_deref(), Some("no math"));
    assert_eq!(runtime::synth::compute_inline("{= 1 / 0}"), None);
}
