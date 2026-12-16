//! Immutable page store: `pages.bin` (concatenated JSON records, mmapped) + `pages.idx`.
use crate::types::{Page, PageId};
use anyhow::{Context, Result};
use memmap2::Mmap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Idx {
    page_ids: Vec<PageId>,
    spans: HashMap<PageId, (u64, u64)>,
}

pub struct PageStore {
    map: Mmap,
    idx: Idx,
}

impl PageStore {
    pub fn build(pages: &[Page], dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut bin = std::io::BufWriter::new(File::create(dir.join("pages.bin"))?);
        let mut idx = Idx { page_ids: Vec::with_capacity(pages.len()), spans: HashMap::new() };
        let mut off = 0u64;
        for p in pages {
            let rec = serde_json::to_vec(p)?;
            bin.write_all(&rec)?;
            idx.page_ids.push(p.page_id.clone());
            idx.spans.insert(p.page_id.clone(), (off, rec.len() as u64));
            off += rec.len() as u64;
        }
        bin.flush()?;
        std::fs::write(dir.join("pages.idx"), serde_json::to_vec(&idx)?)?;
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<PageStore> {
        let file = File::open(dir.join("pages.bin")).context("opening pages.bin")?;
        // SAFETY: the store is written once by `build` and never modified while open.
        let map = unsafe { Mmap::map(&file)? };
        let idx = serde_json::from_slice(&std::fs::read(dir.join("pages.idx"))?)?;
        Ok(PageStore { map, idx })
    }

    pub fn get(&self, id: &str) -> Option<Page> {
        let &(off, len) = self.idx.spans.get(id)?;
        serde_json::from_slice(&self.map[off as usize..(off + len) as usize]).ok()
    }

    pub fn page_ids(&self) -> &[PageId] {
        &self.idx.page_ids
    }

    pub fn iter(&self) -> impl Iterator<Item = Page> + '_ {
        self.idx.page_ids.iter().filter_map(|id| self.get(id))
    }
}
