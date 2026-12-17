//! Tantivy BM25 index over page bodies, plus regex sweeps over the page store.
use crate::store::PageStore;
use crate::types::{DocId, Hit, HitSource, Page, PageId};
use anyhow::{anyhow, Result};
use rayon::prelude::*;
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, Occur, PhraseQuery, Query, TermQuery};
use tantivy::schema::{
    Field, IndexRecordOption, Schema, TextFieldIndexing, TextOptions, Value, FAST, INDEXED, STORED,
    STRING,
};
use tantivy::tokenizer::{Language, LowerCaser, RegexTokenizer, Stemmer, TextAnalyzer};
use tantivy::{doc, Index, IndexReader, TantivyDocument, Term};

const TOKENIZER: &str = "veritas";
// Numbers like 1,250 / 12.5 / 4.2(b) stay single tokens (ENG-R2).
const TOKEN_PATTERN: &str = r"\p{N}+(?:[.,]\p{N}+)*(?:\([a-z0-9]{1,3}\))?|[\p{L}\p{N}]+";
const SNIPPET_RADIUS: usize = 80;
const BM25_PREFILTER: usize = 200;

fn analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(RegexTokenizer::new(TOKEN_PATTERN).expect("valid token pattern"))
        .filter(LowerCaser)
        .filter(Stemmer::new(Language::English))
        .build()
}

/// Tokens as the index sees them.
pub fn tokens(text: &str) -> Vec<String> {
    let mut a = analyzer();
    let mut ts = a.token_stream(text);
    let mut out = Vec::new();
    while ts.advance() {
        out.push(ts.token().text.clone());
    }
    out
}

struct Fields {
    page_id: Field,
    doc_id: Field,
    page_no: Field,
    body: Field,
}

fn schema() -> (Schema, Fields) {
    let mut b = Schema::builder();
    let text = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(TOKENIZER)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let f = Fields {
        page_id: b.add_text_field("page_id", STRING | STORED),
        doc_id: b.add_text_field("doc_id", STRING | FAST),
        page_no: b.add_u64_field("page_no", INDEXED | FAST),
        body: b.add_text_field("body", text),
    };
    (b.build(), f)
}

pub struct Lexical {
    reader: IndexReader,
    f: Fields,
}

impl Lexical {
    pub fn build(pages: &[Page], dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let (schema, f) = schema();
        let index = Index::create_in_dir(dir, schema)?;
        index.tokenizers().register(TOKENIZER, analyzer());
        let mut w = index.writer_with_num_threads::<TantivyDocument>(1, 100_000_000)?;
        for p in pages {
            w.add_document(doc!(
                f.page_id => p.page_id.as_str(),
                f.doc_id => p.doc_id.as_str(),
                f.page_no => p.page_no as u64,
                f.body => p.body(),
            ))?;
        }
        w.commit()?;
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<Lexical> {
        let index = Index::open_in_dir(dir)?;
        index.tokenizers().register(TOKENIZER, analyzer());
        let (_, f) = schema();
        Ok(Lexical { reader: index.reader()?, f })
    }

    /// BM25 over the terms; a multi-token term becomes a phrase query.
    pub fn bm25(&self, query: &str, doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<(PageId, f32)>> {
        self.bm25_terms(&[query], doc_filter, limit)
    }

    fn bm25_terms(&self, terms: &[&str], doc_filter: Option<&[DocId]>, limit: usize) -> Result<Vec<(PageId, f32)>> {
        let mut should: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        for t in terms {
            // A free-text query is split into words; a quoted/explicit term list keeps phrases.
            let toks: Vec<Term> = tokens(t).iter().map(|s| Term::from_field_text(self.f.body, s)).collect();
            match toks.len() {
                0 => {}
                1 => should.push((Occur::Should, Box::new(TermQuery::new(toks[0].clone(), IndexRecordOption::WithFreqs)))),
                _ if terms.len() == 1 => {
                    for term in toks {
                        should.push((Occur::Should, Box::new(TermQuery::new(term, IndexRecordOption::WithFreqs))));
                    }
                }
                _ => should.push((Occur::Should, Box::new(PhraseQuery::new(toks)))),
            }
        }
        if should.is_empty() {
            return Ok(Vec::new());
        }
        let mut q: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, Box::new(BooleanQuery::new(should)))];
        if let Some(docs) = doc_filter {
            let any: Vec<(Occur, Box<dyn Query>)> = docs
                .iter()
                .map(|d| {
                    let t = Term::from_field_text(self.f.doc_id, d);
                    (Occur::Should, Box::new(TermQuery::new(t, IndexRecordOption::Basic)) as Box<dyn Query>)
                })
                .collect();
            q.push((Occur::Must, Box::new(BooleanQuery::new(any))));
        }
        let searcher = self.reader.searcher();
        let top = searcher.search(&BooleanQuery::new(q), &TopDocs::with_limit(limit.max(1)).order_by_score())?;
        top.into_iter()
            .map(|(score, addr)| {
                let d: TantivyDocument = searcher.doc(addr)?;
                let id = d.get_first(self.f.page_id).and_then(|v| v.as_str()).unwrap_or_default().to_string();
                Ok((id, score))
            })
            .collect()
    }
}

pub fn doc_of(page_id: &str) -> &str {
    page_id.rsplit_once(":p").map_or(page_id, |(d, _)| d)
}

/// Exact lexical matching: BM25 over `terms`, a regex sweep, or the sweep restricted to BM25 hits.
pub fn lexical_scan(
    lex: &Lexical,
    store: &PageStore,
    terms: &[&str],
    regex: Option<&str>,
    doc_filter: Option<&[DocId]>,
    limit: usize,
) -> Result<Vec<Hit>> {
    let re = regex.map(Regex::new).transpose().map_err(|e| anyhow!("invalid regex: {e}"))?;
    let term_re = if terms.is_empty() {
        None
    } else {
        let alt: Vec<String> = terms.iter().map(|t| regex::escape(t)).collect();
        Some(Regex::new(&format!("(?i){}", alt.join("|")))?)
    };
    let in_filter = |id: &str| doc_filter.map_or(true, |f| f.iter().any(|d| d == doc_of(id)));

    let scored: Vec<(PageId, f32)> = match (&re, terms.is_empty()) {
        (None, true) => return Ok(Vec::new()),
        (None, false) => lex.bm25_terms(terms, doc_filter, limit)?,
        (Some(re), true) => {
            // shortcut: parses each page per sweep; cache bodies in memory if the bench exceeds 10 ms.
            let mut v: Vec<(usize, PageId, f32)> = store
                .page_ids()
                .par_iter()
                .enumerate()
                .filter(|(_, id)| in_filter(id))
                .filter_map(|(i, id)| {
                    let n = re.find_iter(&store.get(id)?.body()).count();
                    (n > 0).then(|| (i, id.clone(), n as f32))
                })
                .collect();
            v.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
            v.into_iter().map(|(_, id, s)| (id, s)).collect()
        }
        (Some(re), false) => lex
            .bm25_terms(terms, doc_filter, BM25_PREFILTER)?
            .into_iter()
            .filter(|(id, _)| store.get(id).is_some_and(|p| re.is_match(&p.body())))
            .collect(),
    };

    let mut seen = HashMap::new();
    Ok(scored
        .into_iter()
        .filter(|(id, _)| seen.insert(id.clone(), ()).is_none())
        .take(limit)
        .filter_map(|(id, score)| {
            let p = store.get(&id)?;
            let body = p.body();
            let pos = re
                .as_ref()
                .and_then(|r| r.find(&body))
                .or_else(|| term_re.as_ref().and_then(|r| r.find(&body)))
                .map_or(0, |m| m.start());
            Some(Hit { snippet: snippet(&body, pos, SNIPPET_RADIUS), doc_id: p.doc_id, page_id: id, score, source: HitSource::Lexical })
        })
        .collect())
}

/// Up to `radius_chars` characters either side of `byte_pos`, cut on char boundaries.
pub fn snippet(text: &str, byte_pos: usize, radius_chars: usize) -> String {
    let mut pos = byte_pos.min(text.len());
    while !text.is_char_boundary(pos) {
        pos -= 1;
    }
    let before = text[..pos].chars().count();
    text.chars().skip(before.saturating_sub(radius_chars)).take(2 * radius_chars + 1).collect()
}
