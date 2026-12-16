//! Tantivy index over ledger facts (`facts.jsonl`).
use crate::types::{DocId, Fact};
use anyhow::Result;
use std::path::Path;
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, Occur, Query, QueryParser, TermQuery};
use tantivy::schema::{Field, IndexRecordOption, Schema, Value, STORED, STRING, TEXT};
use tantivy::{doc, Index, IndexReader, TantivyDocument, Term};

struct Fields {
    entity: Field,
    metric: Field,
    doc_id: Field,
    json: Field,
}

fn schema() -> (Schema, Fields) {
    let mut b = Schema::builder();
    let f = Fields {
        entity: b.add_text_field("entity", TEXT),
        metric: b.add_text_field("metric", TEXT),
        doc_id: b.add_text_field("doc_id", STRING),
        json: b.add_text_field("json", STORED),
    };
    (b.build(), f)
}

pub struct FactsIndex {
    index: Index,
    reader: IndexReader,
    f: Fields,
}

impl FactsIndex {
    pub fn build(facts: &[Fact], dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let (schema, f) = schema();
        let index = Index::create_in_dir(dir, schema)?;
        let mut w = index.writer_with_num_threads::<TantivyDocument>(1, 50_000_000)?;
        for x in facts {
            w.add_document(doc!(f.entity => x.entity.as_str(), f.metric => x.metric.as_str(),
                f.doc_id => x.doc_id.as_str(), f.json => serde_json::to_string(x)?))?;
        }
        w.commit()?;
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<FactsIndex> {
        let index = Index::open_in_dir(dir)?;
        let reader = index.reader()?;
        let (_, f) = schema();
        Ok(FactsIndex { index, reader, f })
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
