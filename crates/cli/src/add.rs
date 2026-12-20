//! Add PDFs (digital or scanned) to a workspace: copy them in, read every page (OCR where there is no
//! text layer), extract table facts, find contradictions and rebuild the index.
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// Splits what a user typed, pasted or drag-and-dropped into paths: quotes, `\ ` escapes,
/// `file://` URIs (percent-encoded) and a leading `~` are all understood.
pub fn parse_paths(input: &str) -> Vec<PathBuf> {
    let input = input.trim();
    // On Windows `\` separates folders (C:\Users\me\report.pdf); elsewhere it escapes the next character.
    let quoting: &[char] = if cfg!(windows) { &['\'', '"'] } else { &['\'', '"', '\\'] };
    // An unquoted path with spaces, typed by hand, is still one path.
    if !input.contains(quoting) && expand(input).exists() {
        return vec![expand(input)];
    }
    let (mut out, mut cur, mut quote, mut esc) = (Vec::new(), String::new(), None, false);
    for ch in input.chars() {
        match (esc, quote, ch) {
            (true, _, _) => (cur.push(ch), esc = false).1,
            (false, Some(q), _) if ch == q => quote = None,
            (false, Some(_), _) => cur.push(ch),
            (false, None, '\\') if !cfg!(windows) => esc = true,
            (false, None, '\'' | '"') => quote = Some(ch),
            (false, None, c) if c.is_whitespace() => out.extend((!cur.is_empty()).then(|| std::mem::take(&mut cur))),
            (false, None, _) => cur.push(ch),
        }
    }
    out.extend((!cur.is_empty()).then_some(cur));
    out.iter().map(|t| expand(t)).collect()
}

/// `~` and `file://` (percent-encoded) to a plain path.
pub fn expand(token: &str) -> PathBuf {
    if let Some(uri) = token.strip_prefix("file://") {
        return PathBuf::from(percent_decode(uri));
    }
    match token.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => PathBuf::from(format!("{}{rest}", home())),
        Some(rest) if cfg!(windows) && rest.starts_with('\\') => PathBuf::from(format!("{}{rest}", home())),
        _ => PathBuf::from(token),
    }
}

/// `$HOME`; on Windows, where only shells like Git Bash set it, `%USERPROFILE%`.
fn home() -> String {
    std::env::var("HOME").or_else(|e| if cfg!(windows) { std::env::var("USERPROFILE") } else { Err(e) }).unwrap_or_default()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => (out.push(v), i += 3).1,
            (c, _) => (out.push(c), i += 1).1,
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What the add prompt accepts: at least one path, all of which exist.
pub fn sources(input: &str) -> Result<Vec<PathBuf>, String> {
    let paths = parse_paths(input);
    if paths.is_empty() {
        return Err("type, paste or drag in a PDF or a folder".into());
    }
    match paths.iter().find(|p| !p.exists()) {
        Some(p) => Err(format!("not found: {}", p.display())),
        None => Ok(paths),
    }
}

/// Longest unambiguous completion of a partly typed path (directories end in `/`).
pub fn complete(partial: &str) -> String {
    let (dir, stem) = match partial.rfind(|c| c == '/' || (cfg!(windows) && c == '\\')) {
        Some(i) => (&partial[..=i], &partial[i + 1..]),
        None => ("", partial),
    };
    let listing = if dir.is_empty() { PathBuf::from(".") } else { expand(dir) };
    let Ok(rd) = std::fs::read_dir(listing) else { return partial.into() };
    let hits: Vec<(String, bool)> = rd
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path().is_dir())))
        .filter(|(n, _)| n.starts_with(stem) && (stem.starts_with('.') || !n.starts_with('.')))
        .collect();
    match hits.as_slice() {
        [] => partial.into(),
        [(n, true)] => format!("{dir}{n}/"),
        [(n, false)] => format!("{dir}{n}"),
        _ => {
            let first = &hits[0].0;
            let len = hits.iter().map(|(n, _)| first.chars().zip(n.chars()).take_while(|(a, b)| a == b).count()).min().unwrap_or(0);
            format!("{dir}{}", first.chars().take(len).collect::<String>())
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Copied {
    pub added: Vec<PathBuf>,
    pub already: usize,
    pub not_pdf: usize,
}

/// Copies every PDF under `sources` (files or folders, searched recursively) into `corpus`.
/// An identical file already there is skipped; a different file with the same name gets a `-2` suffix.
pub fn copy_pdfs(sources: &[PathBuf], corpus: &Path) -> Result<Copied> {
    let mut found = Vec::new();
    let mut out = Copied::default();
    for s in sources {
        if !s.exists() {
            bail!("{} not found", s.display());
        }
        walk(s, &mut found, &mut out.not_pdf)?;
    }
    std::fs::create_dir_all(corpus).with_context(|| format!("creating {}", corpus.display()))?;
    'files: for src in found {
        let bytes = std::fs::read(&src).with_context(|| format!("reading {}", src.display()))?;
        let (stem, ext) = (src.file_stem().unwrap_or_default().to_string_lossy(), src.extension().unwrap_or_default().to_string_lossy());
        for n in 1.. {
            let dest = corpus.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem}-{n}.{ext}") });
            if !dest.exists() {
                std::fs::write(&dest, &bytes).with_context(|| format!("copying to {}", dest.display()))?;
                out.added.push(dest);
                continue 'files;
            }
            if std::fs::read(&dest)? == bytes {
                out.already += 1;
                continue 'files;
            }
        }
    }
    Ok(out)
}

fn is_pdf(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

fn walk(p: &Path, found: &mut Vec<PathBuf>, not_pdf: &mut usize) -> Result<()> {
    if p.is_dir() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(p)?.flatten().map(|e| e.path()).collect();
        entries.sort();
        for e in entries.iter().filter(|e| !e.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))) {
            walk(e, found, not_pdf)?;
        }
    } else if is_pdf(p) {
        found.push(p.to_path_buf());
    } else {
        *not_pdf += 1;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    Copy,
    Read,
    Facts,
    Index,
    FirstSummary,
    Narrative,
    Summary,
}

pub const STAGES: [(Stage, &str); 7] = [
    (Stage::Copy, "Copy PDFs"),
    (Stage::Read, "Read pages (OCR for scans)"),
    (Stage::Facts, "Table facts + contradictions"),
    (Stage::Index, "Build search index"),
    (Stage::FirstSummary, "First summary (table facts)"),
    (Stage::Narrative, "Narrative facts (background)"),
    (Stage::Summary, "Full summary (background)"),
];

#[derive(Debug, Clone)]
pub struct Note {
    pub stage: Stage,
    pub text: String,
    /// Share of this stage done, when known.
    pub frac: Option<f32>,
}

#[derive(Debug, Default)]
pub struct Report {
    pub copied: Copied,
    pub files: usize,
    pub pages: usize,
    pub scanned: usize,
    pub facts: usize,
    /// Files ingest could not read, with the reason.
    pub skipped: Vec<String>,
    pub secs: f32,
}

/// The workspace a config points at: its index lives in `<workspace>/index`.
pub fn workspace_of(index_dir: &Path) -> PathBuf {
    index_dir.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

/// Copies `sources` into `<ws>/corpus` and rebuilds the workspace. Page conversion is cached by file
/// hash, so only new PDFs are read; the index is rebuilt in full beside the old one, then swapped in.
/// shortcut: full re-embed of the workspace (~50 s per 1,000 pages on CPU); add an embedding cache if workspaces grow past ~20k pages.
pub fn run(ws: &Path, sources: &[PathBuf], mut note: impl FnMut(Note)) -> Result<Report> {
    let t = std::time::Instant::now();
    yield_cpu();
    let say = |stage, text: String, frac| Note { stage, text, frac };
    let corpus = ws.join("corpus");
    let copied = copy_pdfs(sources, &corpus)?;
    note(say(Stage::Copy, format!("{} new PDF(s), {} already here, {} non-PDF file(s) ignored", copied.added.len(), copied.already, copied.not_pdf), Some(1.0)));
    let total = std::fs::read_dir(&corpus)?.flatten().filter(|e| is_pdf(&e.path())).count();
    if total == 0 {
        bail!("no PDFs found in {}", sources.iter().map(|s| s.display().to_string()).collect::<Vec<_>>().join(", "));
    }
    let mut report = Report { copied, ..Default::default() };
    let pages = ws.join("pages.jsonl");
    note(say(Stage::Read, format!("reading {total} PDF(s)"), Some(0.0)));
    python(&["-m", "ingest", "--corpus", &s(&corpus), "--out", &s(&pages), "--cache", "data/cache-ocr", "--workers", "4"], |line| {
        if let Some((k, n, msg)) = ingest_progress(line) {
            report.files += 1;
            if let Some((p, sc)) = msg.split_once(": ").and_then(|(_, r)| r.split_once(" pages (")) {
                report.pages += p.parse::<usize>().unwrap_or(0);
                report.scanned += sc.trim_end_matches(" scanned)").parse::<usize>().unwrap_or(0);
            }
            note(say(Stage::Read, msg, Some(k as f32 / n as f32)));
        } else if let Some(ocr) = line.strip_prefix("ocr ") {
            note(say(Stage::Read, format!("OCR {ocr}"), None));
        } else if let Some(skip) = line.strip_prefix("skip ") {
            report.skipped.push(skip.to_string());
            note(say(Stage::Read, format!("could not read {skip}"), None));
        }
    })?;
    // Every PDF unreadable (encrypted, damaged, not a PDF): stop here rather than report an empty set as ready.
    if std::fs::metadata(&pages).map_or(true, |m| m.len() == 0) {
        bail!("could not read any PDF{}", if report.skipped.is_empty() { String::new() } else { format!(": {}", report.skipped.join("; ")) });
    }
    note(say(Stage::Facts, "extracting table facts".into(), Some(0.0)));
    python(&["-m", "ledger", "tables", "--pages", &s(&pages), "--out", &s(&ws.join("facts.tables.jsonl"))], |_| {})?;
    report.facts = ledger_and_index(ws, Stage::Facts, &mut note)?;
    note(say(Stage::Index, "ready for questions".into(), Some(1.0)));
    report.secs = t.elapsed().as_secs_f32();
    Ok(report)
}

/// Merges table and narrative facts, finds contradictions and rebuilds the index beside the old one;
/// returns the fact count.
fn ledger_and_index(ws: &Path, stage: Stage, note: &mut impl FnMut(Note)) -> Result<usize> {
    let facts = ws.join("facts.jsonl");
    let mut merged = std::fs::read(ws.join("facts.tables.jsonl"))?;
    if let Ok(llm) = std::fs::read(ws.join("facts.llm.jsonl")) {
        merged.extend(llm);
    }
    let n = merged.iter().filter(|&&b| b == b'\n').count();
    std::fs::write(&facts, merged)?;
    note(Note { stage, text: format!("{n} facts; checking for contradictions"), frac: None });
    python(&["-m", "ledger", "contradictions", "--facts", &s(&facts), "--out", &s(&ws.join("contradictions.jsonl"))], |_| {})?;
    let index_stage = if stage == Stage::Facts { Stage::Index } else { stage };
    note(Note { stage: index_stage, text: format!("{n} facts; building the search index"), frac: None });
    let (index, fresh, old) = (ws.join("index"), ws.join("index.new"), ws.join("index.old"));
    for d in [&fresh, &old] {
        if d.exists() {
            std::fs::remove_dir_all(d)?;
        }
    }
    let pages = ws.join("pages.jsonl");
    if index.exists() && pages_unchanged(&pages, &index) {
        // Same pages (enrichment, or re-adding files already here): reuse the embedded index, rebuild only the ledger.
        link_tree(&index, &fresh, "facts")?;
        engine::Engine::build_facts(&facts, &fresh)?;
    } else {
        engine::Engine::build_with(&pages, Some(&facts), &fresh, &mut |done, total| {
            note(Note { stage: index_stage, text: format!("embedding pages {done}/{total}"), frac: Some(done as f32 / total.max(1) as f32) });
        })?;
        record_pages(&pages, &fresh)?;
    }
    swap_in(&index, &fresh, &old)?;
    Ok(n)
}

/// Puts the new index in place. An open engine keeps reading the old files through its handles, so swap by
/// rename, never in place.
#[cfg(unix)]
fn swap_in(index: &Path, fresh: &Path, old: &Path) -> Result<()> {
    if index.exists() {
        std::fs::rename(index, old)?;
    }
    std::fs::rename(fresh, index)?;
    Ok(())
}

/// Windows refuses to rename a folder while any program has a file in it open (the app, `veritas serve`), so
/// `index` is a directory junction (no admin rights needed) to the current build, `index.<n>`: swapping replaces
/// the junction, and a build folder is deleted once nothing has it open any more.
#[cfg(windows)]
fn swap_in(index: &Path, fresh: &Path, _old: &Path) -> Result<()> {
    let ws = index.parent().context("index has no parent folder")?;
    let generation = |n: u32| ws.join(format!("index.{n}"));
    let free = |skip: Option<&Path>| (1..).map(generation).find(|p| !p.exists() && Some(p.as_path()) != skip).unwrap();
    let new = free(None);
    std::fs::rename(fresh, &new)?;
    match std::fs::symlink_metadata(index) {
        Ok(m) if m.file_type().is_symlink() => std::fs::remove_dir(index)?, // the junction only, not its target
        Ok(_) => {
            // An index built before junctions: a real folder, which can only move while nothing has it open.
            std::fs::rename(index, free(Some(&new)))
                .context("the search index is open in another veritas window (the app or veritas serve): close it and add again")?
        }
        Err(_) => {}
    }
    // Both made absolute, which on Windows also turns '/' into '\': cmd reads "data/workspaces/x" as switches.
    let (link, target) = (std::path::absolute(index)?, std::path::absolute(&new)?);
    let ok = std::process::Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(&link).arg(&target)
        .stdout(std::process::Stdio::null()).status()?.success();
    anyhow::ensure!(ok, "could not link {} to {}", link.display(), target.display());
    // Older builds: a folder that can be renamed is one nobody has open; delete those, keep the rest for next time.
    for e in std::fs::read_dir(ws)?.flatten() {
        let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        let is_generation = name.strip_prefix("index.").is_some_and(|n| n.parse::<u32>().is_ok());
        if is_generation && p != new && e.file_type().is_ok_and(|t| t.is_dir()) {
            let trash = ws.join(format!("index.trash.{name}"));
            if std::fs::rename(&p, &trash).is_ok() {
                let _ = std::fs::remove_dir_all(&trash);
            }
        }
    }
    Ok(())
}

fn pages_digest(pages: &Path) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::fs::read(pages).ok()?.hash(&mut h);
    Some(format!("{:016x}", h.finish()))
}

/// True when `index` was built from exactly these pages, so only its ledger part needs rebuilding.
fn pages_unchanged(pages: &Path, index: &Path) -> bool {
    pages_digest(pages).is_some_and(|d| std::fs::read_to_string(index.join("pages.digest")).is_ok_and(|r| r == d))
}

fn record_pages(pages: &Path, index: &Path) -> Result<()> {
    Ok(std::fs::write(index.join("pages.digest"), pages_digest(pages).unwrap_or_default())?)
}

/// Mirrors `src` into `dst` with hard links (instant, no extra disk), leaving out the `skip` subfolder.
fn link_tree(src: &Path, dst: &Path, skip: &str) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let (from, to) = (e.path(), dst.join(e.file_name()));
        if e.file_type()?.is_dir() {
            if e.file_name() != skip {
                link_tree(&from, &to, "")?;
            }
        } else {
            std::fs::hard_link(&from, &to).with_context(|| format!("linking {}", from.display()))?;
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct Enriched {
    pub narrative: usize,
    pub facts: usize,
    /// The summary's last status line, e.g. "12 bullets (10 verified) over 3 filings in 40s".
    pub summary: String,
    pub secs: f32,
}

/// The slow, model-backed half of adding documents, meant to run after `run` while questions are
/// already answerable: narrative facts from prose and scanned pages, contradictions and index again,
/// then the verified summary. Leaves two model slots free for questions. Resumes where it stopped.
pub fn enrich(ws: &Path, llm_url: &str, slots: usize, mut note: impl FnMut(Note)) -> Result<Enriched> {
    let t = std::time::Instant::now();
    yield_cpu();
    let host = llm_url.trim_start_matches("http://").trim_start_matches("https://").trim_end_matches('/');
    let up = host.parse::<std::net::SocketAddr>().ok().or_else(|| std::net::ToSocketAddrs::to_socket_addrs(host).ok()?.next());
    if !up.is_some_and(|a| std::net::TcpStream::connect_timeout(&a, std::time::Duration::from_secs(2)).is_ok()) {
        bail!("model server not reachable at {llm_url}; questions work, but narrative facts and the summary need it (start llama-server, then add again)");
    }
    let mut out = Enriched::default();
    let pages = ws.join("pages.jsonl");
    let workers = slots.saturating_sub(2).max(1).to_string();
    let veritas = std::env::current_exe()?;
    let summarise = |note: &mut dyn FnMut(Note), stage: Stage| -> Result<String> {
        note(Note { stage, text: "summarising each document, then checking every point against its pages".into(), frac: None });
        let mut last = String::new();
        python(
            &["-m", "ledger", "summarise", "--facts", &s(&ws.join("facts.jsonl")), "--contradictions", &s(&ws.join("contradictions.jsonl")), "--pages", &s(&pages),
              "--index", &s(&ws.join("index")), "--out", &s(&ws.join("summary.json")), "--workers", &workers, "--llm", llm_url, "--veritas", &s(&veritas)],
            |line| {
                if line.contains(" bullets (") {
                    last = line.to_string();
                }
            },
        )?;
        note(Note { stage, text: last.clone(), frac: Some(1.0) });
        Ok(last)
    };
    // A first summary from the table facts alone, minutes before the narrative pass is done.
    if std::fs::metadata(ws.join("facts.tables.jsonl")).is_ok_and(|m| m.len() > 0) && !ws.join("summary.json").exists() {
        summarise(&mut note, Stage::FirstSummary)?;
    }
    note(Note { stage: Stage::Narrative, text: "reading prose and scanned pages".into(), frac: Some(0.0) });
    python(&["-m", "ledger", "extract", "--pages", &s(&pages), "--out", &s(&ws.join("facts.llm.jsonl")), "--failed", &s(&ws.join("facts.llm.failed")), "--workers", &workers, "--llm", llm_url], |line| {
        if let Some((k, n, msg)) = ingest_progress(line) {
            out.narrative += msg.rsplit_once(": ").and_then(|(_, r)| r.trim_end_matches(" facts").parse::<usize>().ok()).unwrap_or(0);
            note(Note { stage: Stage::Narrative, text: format!("{} new facts · {msg}", out.narrative), frac: Some(k as f32 / n as f32) });
        }
    })?;
    out.facts = ledger_and_index(ws, Stage::Narrative, &mut note)?;
    out.summary = summarise(&mut note, Stage::Summary)?;
    out.secs = t.elapsed().as_secs_f32();
    Ok(out)
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

/// CPU priority for pipeline work (OCR, extraction, embedding): the app and its questions always come first.
#[cfg(unix)]
const BACKGROUND_NICE: i32 = 10;

/// Lowers the calling thread (Linux: threads have their own priority; threads it starts, like the
/// embedder's pool, inherit it). The app's own thread is left alone.
#[cfg(unix)]
fn yield_cpu() {
    // SAFETY: setpriority only reads its integer arguments; who = 0 is the calling thread on Linux.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, BACKGROUND_NICE);
    }
}

/// Windows: lowers the calling thread only; threads started later (the embedder's pool) keep normal priority.
#[cfg(windows)]
fn yield_cpu() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    const THREAD_PRIORITY_LOWEST: i32 = -2;
    // SAFETY: GetCurrentThread returns a pseudo-handle for this thread; nothing is freed.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}

/// `nice -n 10 uv run --no-sync python`: the pipeline's Python steps at background CPU priority.
#[cfg(unix)]
fn python_command() -> std::process::Command {
    let mut c = std::process::Command::new("nice");
    c.args(["-n", &BACKGROUND_NICE.to_string(), "uv", "run", "--no-sync", "python"]);
    c
}

/// Windows has no `nice`: the process starts in the below-normal priority class, which its children (the OCR
/// workers) inherit. UTF-8 mode so file names and page text survive the pipe whatever the system code page.
#[cfg(windows)]
fn python_command() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    let mut c = std::process::Command::new("uv");
    c.args(["run", "--no-sync", "python"]).env("PYTHONUTF8", "1").creation_flags(BELOW_NORMAL_PRIORITY_CLASS);
    c
}

/// Runs an offline Python step (`uv run --no-sync python …` from the repo root), handing each stderr line to `line`.
fn python(args: &[&str], mut line: impl FnMut(&str)) -> Result<()> {
    use std::io::BufRead;
    let mut child = python_command()
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("running the Python tools needs `uv` on PATH, started from the Veritas-RLM folder")?;
    let mut tail = Vec::new();
    for l in std::io::BufReader::new(child.stderr.take().expect("piped")).lines() {
        let l = l?;
        line(&l);
        tail.push(l);
        if tail.len() > 5 {
            tail.remove(0);
        }
    }
    if !child.wait()?.success() {
        bail!("python {} failed: {}", args[..2.min(args.len())].join(" "), tail.join(" | "));
    }
    Ok(())
}

/// One line of `python -m ingest` progress: `[3/10] name.pdf: 120 pages (4 scanned)`.
pub fn ingest_progress(line: &str) -> Option<(usize, usize, String)> {
    let (counts, rest) = line.strip_prefix('[')?.split_once("] ")?;
    let (k, n) = counts.split_once('/')?;
    Some((k.parse().ok()?, n.parse().ok()?, rest.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(windows))] // shell escapes (`a\ b`) and $HOME; windows_paths_keep_their_backslashes covers Windows
    fn pasted_and_dropped_paths_are_understood() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(parse_paths("  '/tmp/a b.pdf'\n"), [PathBuf::from("/tmp/a b.pdf")]);
        assert_eq!(parse_paths(r"/tmp/a\ b.pdf"), [PathBuf::from("/tmp/a b.pdf")]);
        assert_eq!(parse_paths("file:///tmp/a%20b.pdf"), [PathBuf::from("/tmp/a b.pdf")]);
        assert_eq!(parse_paths("\"~/x.pdf\""), [PathBuf::from(format!("{home}/x.pdf"))]);
        assert_eq!(parse_paths("'/a.pdf' '/b c.pdf'"), [PathBuf::from("/a.pdf"), PathBuf::from("/b c.pdf")]);
        assert!(parse_paths("   ").is_empty());
    }

    #[test]
    fn folders_are_searched_and_duplicates_skipped() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("in");
        std::fs::create_dir_all(src.join("nested")).unwrap();
        std::fs::write(src.join("nested/x.PDF"), b"%PDF x").unwrap();
        std::fs::write(src.join("y.pdf"), b"%PDF y").unwrap();
        std::fs::write(src.join("notes.txt"), b"hi").unwrap();
        let corpus = t.path().join("ws/corpus");
        let first = copy_pdfs(&[src.clone()], &corpus).unwrap();
        assert_eq!((first.added.len(), first.already, first.not_pdf), (2, 0, 1));
        assert!(corpus.join("x.PDF").exists() && corpus.join("y.pdf").exists());
        let again = copy_pdfs(&[src.clone()], &corpus).unwrap();
        assert_eq!((again.added.len(), again.already), (0, 2), "re-adding the same files copies nothing");
        let other = t.path().join("other/y.pdf");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, b"%PDF different").unwrap();
        let clash = copy_pdfs(&[other], &corpus).unwrap();
        assert_eq!(clash.added, [corpus.join("y-2.pdf")]);
    }

    #[test]
    fn a_missing_path_is_an_error_naming_it() {
        let e = copy_pdfs(&[PathBuf::from("/no/such/file.pdf")], Path::new("/tmp/unused")).unwrap_err();
        assert!(e.to_string().contains("/no/such/file.pdf"));
    }

    #[test]
    fn tab_completes_to_the_common_prefix() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("reports-2024")).unwrap();
        std::fs::create_dir(t.path().join("reports-2025")).unwrap();
        std::fs::write(t.path().join("summary.pdf"), b"").unwrap();
        let base = t.path().display().to_string();
        assert_eq!(complete(&format!("{base}/rep")), format!("{base}/reports-202"));
        assert_eq!(complete(&format!("{base}/su")), format!("{base}/summary.pdf"));
        assert_eq!(complete(&format!("{base}/reports-2024")), format!("{base}/reports-2024/"));
        assert_eq!(complete(&format!("{base}/zzz")), format!("{base}/zzz"));
    }

    #[test]
    #[cfg(windows)]
    fn windows_paths_keep_their_backslashes() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("annual report.pdf"), t.path().join("budget.pdf"));
        std::fs::write(&a, b"%PDF").unwrap();
        std::fs::write(&b, b"%PDF").unwrap();
        assert_eq!(parse_paths(&a.display().to_string()), [a.clone()], "typed by hand, unquoted, with a space");
        assert_eq!(parse_paths(&format!("\"{}\" {}", a.display(), b.display())), [a.clone(), b.clone()], "as dropped onto Windows Terminal");
        let base = t.path().display().to_string();
        assert_eq!(complete(&format!("{base}\\bud")), format!("{base}\\budget.pdf"));
    }

    #[test]
    fn prompt_input_is_checked_before_anything_runs() {
        assert_eq!(sources("  "), Err("type, paste or drag in a PDF or a folder".to_string()));
        assert_eq!(sources("'/no/such.pdf'"), Err("not found: /no/such.pdf".to_string()));
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a b.pdf");
        std::fs::write(&p, b"%PDF").unwrap();
        assert_eq!(sources(&format!("'{}'", p.display())), Ok(vec![p]));
    }

    #[test]
    fn an_index_copy_shares_files_but_leaves_out_the_facts() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst) = (t.path().join("index"), t.path().join("index.new"));
        std::fs::create_dir_all(src.join("tantivy")).unwrap();
        std::fs::create_dir_all(src.join("facts")).unwrap();
        std::fs::write(src.join("vectors.usearch"), b"v").unwrap();
        std::fs::write(src.join("tantivy/seg"), b"s").unwrap();
        std::fs::write(src.join("facts/f"), b"f").unwrap();
        link_tree(&src, &dst, "facts").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let ino = |p: &Path| std::fs::metadata(p).unwrap().ino();
            assert_eq!(ino(&src.join("vectors.usearch")), ino(&dst.join("vectors.usearch")), "hard link, not a copy");
        }
        #[cfg(windows)]
        {
            // A write through one name shows through the other only when both are the same file.
            std::fs::write(src.join("vectors.usearch"), b"w").unwrap();
            assert_eq!(std::fs::read(dst.join("vectors.usearch")).unwrap(), b"w", "hard link, not a copy");
        }
        assert!(dst.join("tantivy/seg").exists());
        assert!(!dst.join("facts").exists(), "facts are rebuilt, never written through a shared link");
    }

    #[test]
    #[cfg(windows)]
    fn the_index_is_swapped_while_a_reader_holds_it_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tempfile::tempdir().unwrap();
        let (index, fresh, old) = (t.path().join("index"), t.path().join("index.new"), t.path().join("index.old"));
        let build = |tag: &str| {
            std::fs::create_dir_all(&fresh).unwrap();
            std::fs::write(fresh.join("vectors.usearch"), tag).unwrap();
        };
        // An index from before junctions: a real folder, not open.
        std::fs::create_dir_all(&index).unwrap();
        std::fs::write(index.join("vectors.usearch"), "v0").unwrap();
        build("v1");
        swap_in(&index, &fresh, &old).unwrap();
        assert!(std::fs::symlink_metadata(&index).unwrap().file_type().is_symlink(), "index is now a junction");
        assert_eq!(std::fs::read_to_string(index.join("vectors.usearch")).unwrap(), "v1");
        // A reader (the app) holds the current build open the way Windows programs do, without delete sharing.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1 /* FILE_SHARE_READ */).open(index.join("vectors.usearch")).unwrap();
        build("v2");
        swap_in(&index, &fresh, &old).unwrap();
        assert_eq!(std::fs::read_to_string(index.join("vectors.usearch")).unwrap(), "v2", "new readers see the new build");
        let builds = || std::fs::read_dir(t.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("index.")).count();
        assert_eq!(builds(), 2, "the build still open is kept");
        drop(held);
        build("v3");
        swap_in(&index, &fresh, &old).unwrap();
        assert_eq!(std::fs::read_to_string(index.join("vectors.usearch")).unwrap(), "v3");
        assert_eq!(builds(), 1, "builds nobody has open are deleted");
    }

    #[test]
    #[cfg(windows)]
    fn pipeline_steps_run_at_background_priority() {
        let mut class = String::new();
        python(&["-c", "import ctypes, sys; k = ctypes.windll.kernel32; k.GetCurrentProcess.restype = ctypes.c_void_p; k.GetPriorityClass.argtypes = [ctypes.c_void_p]; print(k.GetPriorityClass(k.GetCurrentProcess()), file=sys.stderr)"], |l| class = l.to_string()).unwrap();
        assert_eq!(class, "16384", "OCR and extraction must yield the CPU to the app: priority class {class} (BELOW_NORMAL is 16384)");
    }

    #[test]
    #[cfg(unix)]
    fn pipeline_steps_run_at_background_priority() {
        let mut nice = String::new();
        python(&["-c", "import os, sys; print(os.nice(0), file=sys.stderr)"], |l| nice = l.to_string()).unwrap();
        assert!(nice.parse::<i32>().unwrap() >= BACKGROUND_NICE, "OCR and extraction must yield the CPU to the app: nice {nice}");
    }

    #[test]
    fn an_index_is_reused_only_for_the_pages_it_was_built_from() {
        let t = tempfile::tempdir().unwrap();
        let (pages, index) = (t.path().join("pages.jsonl"), t.path().join("index"));
        std::fs::create_dir_all(&index).unwrap();
        std::fs::write(&pages, "{\"page_id\": \"a:p1\"}\n").unwrap();
        assert!(!pages_unchanged(&pages, &index), "no record yet");
        record_pages(&pages, &index).unwrap();
        assert!(pages_unchanged(&pages, &index));
        std::fs::write(&pages, "{\"page_id\": \"a:p1\"}\n{\"page_id\": \"b:p1\"}\n").unwrap();
        assert!(!pages_unchanged(&pages, &index), "a new page means a new index");
    }

    #[test]
    fn ingest_progress_lines_parse() {
        assert_eq!(ingest_progress("[3/10] budget.pdf: 120 pages (4 scanned)"), Some((3, 10, "budget.pdf: 120 pages (4 scanned)".into())));
        assert_eq!(ingest_progress("some warning"), None);
    }
}
