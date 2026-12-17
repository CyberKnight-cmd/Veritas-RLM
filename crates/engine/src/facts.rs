//! Tantivy index over ledger facts (`facts.jsonl`).
use crate::types::{DocId, Fact};
use anyhow::Result;
use std::path::Path;
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, BoostQuery, Occur, Query, QueryParser, TermQuery};
use tantivy::schema::{Field, IndexRecordOption, Schema, Value, STORED, STRING, TEXT};
use tantivy::{doc, Index, IndexReader, TantivyDocument, Term};

struct Fields {
    fact_id: Field,
    entity: Field,
    metric: Field,
    doc_id: Field,
    entity_key: Field,
    period: Field,
    json: Field,
}

/// Lowercase alphanumerics only: "Johnson & Johnson" and "JOHNSON_JOHNSON" both become "johnsonjohnson".
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Question words that never name a metric (FinanceBench-style boilerplate included).
const STOP: &[&str] = &[
    "a", "about", "according", "all", "amount", "an", "analyst", "and", "answer", "any", "are", "as", "assume", "at", "based",
    "be", "billion", "billions", "by", "calculate", "can", "company", "compared", "data", "details", "did", "do", "does", "end",
    "equities", "following", "for", "from", "give", "has", "have", "how", "if", "in", "information", "is", "it", "its", "line",
    "item", "items", "million", "millions", "number", "of", "on", "or", "primarily", "public", "question", "relying", "response",
    "round", "shown", "that", "the", "their", "this", "to", "total", "two", "decimal", "places",
    "usd", "use", "using", "value", "was", "were", "what", "which", "with", "year", "years", "you", "your", "fiscal", "fy",
];

/// Finance abbreviations analysts use for statement line items.
fn expand(q: &str) -> String {
    const ABBR: [(&str, &str); 9] = [
        (r"\bp&l\b|\bprofit and loss\b", "income statement"),
        (r"\bpp&?n?e\b", "property plant equipment"),
        (r"\bcapex\b", "capital expenditure"),
        (r"\bcogs\b", "cost goods sold"),
        (r"\bd&a\b", "depreciation amortization"),
        (r"\beps\b", "per share"),
        (r"\bsg&a\b", "selling general administrative"),
        (r"\bebit\b", "operating income"),
        (r"\bocf\b|\bcash from operations\b", "operating cash flow"),
    ];
    ABBR.iter().fold(q.to_lowercase(), |acc, (rx, to)| regex::Regex::new(rx).map_or(acc.clone(), |r| r.replace_all(&acc, *to).into_owned()))
}

/// Entity key without legal suffixes, so "Acme Ltd" matches a question that says "Acme".
fn entity_key(s: &str) -> String {
    const SUFFIXES: [&str; 9] = ["ltd", "limited", "inc", "corp", "corporation", "co", "plc", "llc", "company"];
    let mut words: Vec<&str> = s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    while words.len() > 1 && SUFFIXES.contains(&words[words.len() - 1].to_lowercase().as_str()) {
        words.pop();
    }
    norm(&words.concat())
}

fn schema() -> (Schema, Fields) {
    let mut b = Schema::builder();
    let f = Fields {
        fact_id: b.add_text_field("fact_id", STRING),
        entity: b.add_text_field("entity", TEXT),
        metric: b.add_text_field("metric", TEXT),
        doc_id: b.add_text_field("doc_id", STRING),
        entity_key: b.add_text_field("entity_key", STRING),
        period: b.add_text_field("period", STRING),
        json: b.add_text_field("json", STORED),
    };
    (b.build(), f)
}

pub struct FactsIndex {
    index: Index,
    reader: IndexReader,
    f: Fields,
    /// Normalised entity names, for spotting which entities a question is about.
    entities: Vec<String>,
    /// fact_id -> fact_ids it contradicts (from the ledger's contradictions.jsonl).
    conflicts: std::collections::HashMap<String, Vec<String>>,
}

impl FactsIndex {
    pub fn build(facts: &[Fact], dir: &Path) -> Result<()> {
        if dir.exists() {
            std::fs::remove_dir_all(dir)?; // rebuilds replace the ledger
        }
        std::fs::create_dir_all(dir)?;
        let (schema, f) = schema();
        let index = Index::create_in_dir(dir, schema)?;
        let mut w = index.writer_with_num_threads::<TantivyDocument>(1, 50_000_000)?;
        for x in facts {
            w.add_document(doc!(f.fact_id => x.fact_id.as_str(), f.entity => x.entity.as_str(), f.metric => x.metric.as_str(),
                f.doc_id => x.doc_id.as_str(), f.entity_key => entity_key(&x.entity), f.period => x.period.as_deref().unwrap_or(""),
                f.json => serde_json::to_string(x)?))?;
        }
        w.commit()?;
        let mut entities: Vec<String> = facts.iter().map(|x| entity_key(&x.entity)).filter(|e| !e.is_empty()).collect();
        entities.sort();
        entities.dedup();
        std::fs::write(dir.join("entities.json"), serde_json::to_vec(&entities)?)?;
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<FactsIndex> {
        let index = Index::open_in_dir(dir)?;
        let reader = index.reader()?;
        let (_, f) = schema();
        let read = |name: &str| std::fs::read(dir.join(name)).ok();
        let entities = read("entities.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let conflicts = read("conflicts.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Ok(FactsIndex { index, reader, f, entities, conflicts })
    }

    /// Stores contradiction groups (each a list of fact_ids) as a fact_id -> others map next to the index.
    pub fn write_conflicts(groups: &[Vec<String>], dir: &Path) -> Result<()> {
        let mut map: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
        for g in groups {
            for a in g {
                map.entry(a).or_default().extend(g.iter().filter(|b| *b != a).map(String::as_str));
            }
        }
        std::fs::write(dir.join("conflicts.json"), serde_json::to_vec(&map)?)?;
        Ok(())
    }

    pub fn get(&self, fact_id: &str) -> Result<Option<Fact>> {
        let searcher = self.reader.searcher();
        let q = TermQuery::new(Term::from_field_text(self.f.fact_id, fact_id), IndexRecordOption::Basic);
        let Some((_, addr)) = searcher.search(&q, &TopDocs::with_limit(1).order_by_score())?.into_iter().next() else {
            return Ok(None);
        };
        let d: TantivyDocument = searcher.doc(addr)?;
        Ok(Some(serde_json::from_str(d.get_first(self.f.json).and_then(|v| v.as_str()).unwrap_or("{}"))?))
    }

    pub fn len(&self) -> u64 {
        self.reader.searcher().num_docs()
    }

    /// Every contradicting pair once, as (smaller fact_id, larger fact_id).
    pub fn conflict_pairs(&self) -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = self
            .conflicts
            .iter()
            .flat_map(|(a, bs)| bs.iter().filter(move |b| a < *b).map(move |b| (a.clone(), b.clone())))
            .collect();
        pairs.sort();
        pairs
    }

    /// Facts that contradict `fact_id`.
    pub fn conflicts_of(&self, fact_id: &str) -> Result<Vec<Fact>> {
        let ids = self.conflicts.get(fact_id).map(Vec::as_slice).unwrap_or_default();
        Ok(ids.iter().filter_map(|id| self.get(id).transpose()).collect::<Result<_>>()?)
    }

    /// Ledger-first lookup from a raw question: facts about the entities it names, for the years it names
    /// and the year before (growth questions), ranked by metric match with the named year boosted.
    /// Empty when the question names no known entity.
    pub fn search(&self, question: &str, limit: usize) -> Result<Vec<Fact>> {
        let q = norm(question);
        let ents: Vec<&String> = self.entities.iter().filter(|e| q.contains(String::as_str(e))).collect();
        if ents.is_empty() {
            return Ok(Vec::new());
        }
        let term = |field, v: &str| Box::new(TermQuery::new(Term::from_field_text(field, v), IndexRecordOption::Basic)) as Box<dyn Query>;
        let any = |qs: Vec<Box<dyn Query>>| Box::new(BooleanQuery::new(qs.into_iter().map(|q| (Occur::Should, q)).collect())) as Box<dyn Query>;
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, any(ents.iter().map(|e| term(self.f.entity_key, e)).collect()))];
        let years: Vec<u32> = regex::Regex::new(r"(?:19|20)\d{2}")?.find_iter(question).filter_map(|m| m.as_str().parse().ok()).collect();
        if !years.is_empty() {
            let periods: Vec<Box<dyn Query>> = years.iter().flat_map(|&y| [y, y - 1]).map(|y| term(self.f.period, &format!("FY{y}"))).collect();
            clauses.push((Occur::Must, any(periods)));
            for y in &years {
                clauses.push((Occur::Should, Box::new(BoostQuery::new(term(self.f.period, &format!("FY{y}")), 2.0))));
            }
        }
        let words: Vec<String> = expand(question)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() > 1 && !STOP.contains(w) && !w.chars().all(|c| c.is_ascii_digit()))
            .filter(|w| !(w.starts_with("fy") && w[2..].chars().all(|c| c.is_ascii_digit())))
            .filter(|w| !ents.iter().any(|e| String::as_str(e) == *w))
            .map(str::to_string)
            .collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let (metric_q, _) = QueryParser::for_index(&self.index, vec![self.f.metric]).parse_query_lenient(&words.join(" "));
        clauses.push((Occur::Must, metric_q));
        let searcher = self.reader.searcher();
        let top = searcher.search(&BooleanQuery::new(clauses), &TopDocs::with_limit(limit.max(1)).order_by_score())?;
        top.into_iter()
            .map(|(_, addr)| {
                let d: TantivyDocument = searcher.doc(addr)?;
                Ok(serde_json::from_str(d.get_first(self.f.json).and_then(|v| v.as_str()).unwrap_or("{}"))?)
            })
            .collect()
    }

    /// For people browsing the ledger: facts whose metric or entity contain every word typed, best match first.
    pub fn browse(&self, query: &str, limit: usize) -> Result<Vec<Fact>> {
        let mut qp = QueryParser::for_index(&self.index, vec![self.f.metric, self.f.entity]);
        qp.set_conjunction_by_default();
        let (q, _) = qp.parse_query_lenient(query);
        let searcher = self.reader.searcher();
        searcher
            .search(&q, &TopDocs::with_limit(limit.max(1)).order_by_score())?
            .into_iter()
            .map(|(_, addr)| {
                let d: TantivyDocument = searcher.doc(addr)?;
                Ok(serde_json::from_str(d.get_first(self.f.json).and_then(|v| v.as_str()).unwrap_or("{}"))?)
            })
            .collect()
    }

    pub fn lookup(&self, entity: Option<&str>, metric: Option<&str>, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<Fact>> {
        let mut must: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        for (field, text) in [(self.f.entity, entity), (self.f.metric, metric)] {
            if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                let mut qp = QueryParser::for_index(&self.index, vec![field]);
                qp.set_conjunction_by_default();
                must.push((Occur::Must, qp.parse_query_lenient(t).0));
            }
        }
        if let Some(docs) = doc_filter {
            let any = docs.iter().map(|d| {
                (Occur::Should, Box::new(TermQuery::new(Term::from_field_text(self.f.doc_id, d), IndexRecordOption::Basic)) as Box<dyn Query>)
            });
            must.push((Occur::Must, Box::new(BooleanQuery::new(any.collect()))));
        }
        if must.is_empty() {
            return Ok(Vec::new());
        }
        let searcher = self.reader.searcher();
        let top = searcher.search(&BooleanQuery::new(must), &TopDocs::with_limit(limit.max(1)).order_by_score())?;
        top.into_iter()
            .map(|(_, addr)| {
                let d: TantivyDocument = searcher.doc(addr)?;
                Ok(serde_json::from_str(d.get_first(self.f.json).and_then(|v| v.as_str()).unwrap_or("{}"))?)
            })
            .collect()
    }
}
