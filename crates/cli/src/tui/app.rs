//! TUI state: one struct per tab, key handling, and folding runtime events into the live answer.
use super::highlight::best_lines;
use engine::{CorpusStats, Fact, Page, PageId};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use runtime::answer::{Answer, Claim, Conflict, Status, TraceEntry};
use runtime::ask::{ask, Ctx};
use runtime::events::Event;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::add;

pub enum Msg {
    Rt(Event),
    Add(add::Note),
    Added(Result<(add::Report, Box<engine::Engine>), String>),
    Enriched(Result<(add::Enriched, Box<engine::Engine>), String>),
}

/// A background `add` into this workspace.
pub struct AddJob {
    pub started: Instant,
    pub stage: add::Stage,
    pub frac: Option<f32>,
    pub line: String,
    pub error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Ask,
    Summary,
    Ledger,
    Conflicts,
    Library,
    Eval,
}

pub const TABS: [(Tab, &str); 6] = [(Tab::Ask, "Ask"), (Tab::Summary, "Summary"), (Tab::Ledger, "Ledger"), (Tab::Conflicts, "Conflicts"), (Tab::Library, "Library"), (Tab::Eval, "Eval")];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
}

/// One question in flight or finished, built from the runtime's event stream.
pub struct Run {
    pub question: String,
    pub started: Instant,
    pub deadline: Duration,
    pub phase: String,
    pub claims: Vec<Claim>,
    pub conflicts: Vec<Conflict>,
    pub trace: Vec<TraceEntry>,
    pub pages_seen: HashSet<PageId>,
    pub done: Option<Answer>,
    pub error: Option<String>,
}

impl Run {
    pub fn new(question: &str, deadline: Duration) -> Run {
        Run { question: question.into(), started: Instant::now(), deadline, phase: "starting".into(), claims: Vec::new(), conflicts: Vec::new(), trace: Vec::new(), pages_seen: HashSet::new(), done: None, error: None }
    }

    pub fn apply(&mut self, e: Event) {
        match e {
            Event::Started => self.phase = "reading the ledger".into(),
            Event::Tool(t) => {
                self.phase = format!("{} → {} results", t.tool, t.result_count);
                self.trace.push(t);
            }
            Event::Hits { page_ids } => {
                self.pages_seen.extend(page_ids);
                self.phase = format!("reading {} pages", self.pages_seen.len());
            }
            Event::Claim(c) => {
                self.phase = "writing claims".into();
                self.claims.push(c);
            }
            Event::Verdict { index, verdict, score } => {
                self.phase = "verifying against pages".into();
                if let Some(c) = self.claims.get_mut(index) {
                    c.verdict = Some(verdict);
                    c.score = Some(score);
                }
            }
            Event::Error { message } => self.error = Some(message),
            Event::Done(a) => {
                self.claims = a.claims.clone();
                self.conflicts = a.conflicts.clone();
                self.phase = match a.status {
                    Status::Complete => "complete".into(),
                    Status::DeadlineCut => "cut at the deadline".into(),
                    Status::Error => "error".into(),
                };
                self.done = Some(a);
            }
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.done.as_ref().map_or_else(|| self.started.elapsed(), |a| Duration::from_millis(a.elapsed_ms))
    }
}

/// A page on screen plus the lines to light up.
#[derive(Default)]
pub struct Viewer {
    pub page: Option<Page>,
    pub body: String,
    pub hl: Vec<usize>,
    pub scroll: u16,
    key: (String, String),
}

impl Viewer {
    fn show(&mut self, ctx: &Ctx, page_id: Option<&str>, needle: &str) {
        let key = (page_id.unwrap_or_default().to_string(), needle.to_string());
        if key == self.key {
            return;
        }
        self.page = page_id.and_then(|id| ctx.engine.store().get(id));
        self.body = self.page.as_ref().map(Page::body).unwrap_or_default();
        self.hl = if needle.is_empty() { Vec::new() } else { best_lines(&self.body, needle) };
        self.scroll = self.hl.first().map_or(0, |&l| l.saturating_sub(3) as u16);
        self.key = key;
    }
}

/// `summary.json` (contracts/summary.schema.json) from `python -m ledger summarise`.
#[derive(serde::Deserialize)]
pub struct Summary {
    pub generated_at: String,
    pub page_count: u64,
    pub fact_count: u64,
    pub corpus: Section,
    pub documents: Vec<Section>,
}

#[derive(serde::Deserialize)]
pub struct Section {
    pub title: String,
    pub bullets: Vec<Bullet>,
}

#[derive(serde::Deserialize)]
pub struct Bullet {
    pub text: String,
    pub page_ids: Vec<PageId>,
    pub verdict: runtime::answer::Verdict,
    pub score: Option<f32>,
    #[serde(default)]
    pub conflict: bool,
}

impl Summary {
    /// The corpus overview first, then each filing that has bullets.
    pub fn sections(&self) -> Vec<&Section> {
        std::iter::once(&self.corpus).chain(self.documents.iter().filter(|d| !d.bullets.is_empty())).collect()
    }
}

pub struct Doc {
    pub id: String,
    pub title: String,
    pub pages: Vec<PageId>,
    pub scanned: bool,
}

pub struct App {
    pub ctx: Arc<Ctx>,
    rt: tokio::runtime::Handle,
    tx: mpsc::Sender<Msg>,
    corpus: PathBuf,
    pub quit: bool,
    pub tab: Tab,
    pub mode: Mode,
    pub help: bool,
    pub status: Option<(String, Instant)>,
    pub stats: CorpusStats,
    pub started: Instant,
    // Ask
    pub input: String,
    pub history: Vec<String>,
    hist_pos: Option<usize>,
    pub deadline_ms: u64,
    pub run: Option<Run>,
    pub claim_sel: usize,
    pub cite_sel: usize,
    // Summary
    pub summary: Option<Summary>,
    pub sec_sel: usize,
    pub bullet_sel: usize,
    // Ledger
    pub query: String,
    pub facts: Vec<Fact>,
    pub fact_sel: usize,
    pub conflicted: HashSet<String>,
    // Conflicts
    pub pairs: Vec<(Fact, Fact)>,
    pub pair_sel: usize,
    // Library
    pub docs: Vec<Doc>,
    pub filter: String,
    pub doc_sel: usize,
    pub page_sel: usize,
    // Eval
    pub passes: Vec<serde_json::Value>,
    pub pass_sel: usize,
    pub viewer: Viewer,
    pub viewer_b: Viewer,
    // Adding documents
    pub prompt: Option<String>,
    pub job: Option<AddJob>,
    pub workspace: PathBuf,
    summary_path: PathBuf,
    llm_url: String,
    llm_slots: usize,
}

pub struct Opts {
    pub deadline_ms: u64,
    pub corpus: PathBuf,
    pub eval: PathBuf,
    pub questions: PathBuf,
    pub summary: PathBuf,
    /// Where stderr goes while the screen is up.
    pub log: PathBuf,
    /// Where `a` adds documents (holds corpus/ and index/).
    pub workspace: PathBuf,
    pub llm_url: String,
    pub llm_slots: usize,
    /// Start the background half of adding (narrative facts, summary) as soon as the app is up.
    pub enrich: bool,
}

fn load_passes(eval: &std::path::Path) -> Vec<serde_json::Value> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(eval.join("passes"))
        .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    paths.sort();
    paths.iter().filter_map(|p| serde_json::from_slice::<serde_json::Value>(&std::fs::read(p).ok()?).ok()).filter(|v| v.get("pass").is_some()).collect()
}

fn load_docs(ctx: &Ctx) -> Vec<Doc> {
    let store = ctx.engine.store();
    let mut docs: Vec<Doc> = Vec::new();
    for id in store.page_ids() {
        let d = engine::lexical::doc_of(id);
        if docs.last().is_none_or(|x| x.id != d) {
            let first = store.get(id);
            let title = first.as_ref().and_then(|p| p.doc_title.clone()).unwrap_or_else(|| d.to_string());
            let scanned = first.is_some_and(|p| p.route == engine::Route::Scanned);
            docs.push(Doc { id: d.to_string(), title, pages: Vec::new(), scanned });
        }
        docs.last_mut().unwrap().pages.push(id.clone());
    }
    let no = |id: &str| id.rsplit_once(":p").and_then(|(_, n)| n.parse::<u32>().ok()).unwrap_or(0);
    for d in &mut docs {
        d.pages.sort_by_key(|p| no(p));
    }
    docs.sort_by(|a, b| a.title.cmp(&b.title));
    docs
}

fn enrich_into(ws: &std::path::Path, llm: &str, slots: usize, tx: &mpsc::Sender<Msg>) {
    let note_tx = tx.clone();
    let r = add::enrich(ws, llm, slots, |n| {
        let _ = note_tx.send(Msg::Add(n));
    })
    .and_then(|e| Ok((e, Box::new(engine::Engine::open(&ws.join("index"))?))))
    .map_err(|e| format!("{e:#}"));
    let _ = tx.send(Msg::Enriched(r));
}

fn load_summary(p: &std::path::Path) -> Option<Summary> {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// A PDF viewer on Windows: SumatraPDF opens at the page, then Edge (on every Windows 10/11; its viewer honours
/// #page=N), else the default PDF app via Explorer (first page).
#[cfg(windows)]
fn windows_viewer(path: &std::path::Path, n: &str, have: impl Fn(&str) -> bool) -> (String, Vec<String>) {
    let full = std::fs::canonicalize(path).unwrap_or(path.to_path_buf()).display().to_string();
    let full = full.strip_prefix(r"\\?\").unwrap_or(&full).to_string();
    let env_dir = |v: &str| std::env::var_os(v).map(std::path::PathBuf::from);
    let sumatra = env_dir("LOCALAPPDATA").map(|d| d.join(r"SumatraPDF\SumatraPDF.exe")).filter(|p| p.is_file());
    if have("SumatraPDF.exe") || sumatra.is_some() {
        let bin = sumatra.map_or("SumatraPDF.exe".into(), |p| p.display().to_string());
        return (bin, vec!["-page".into(), n.into(), full]);
    }
    let edge = ["ProgramFiles(x86)", "ProgramFiles"].into_iter().filter_map(env_dir).map(|d| d.join(r"Microsoft\Edge\Application\msedge.exe")).find(|p| p.is_file());
    if let Some(edge) = edge {
        let url: String = full.chars().map(|c| match c {
            '\\' => "/".into(),
            ' ' => "%20".into(),
            '#' => "%23".into(),
            '%' => "%25".into(),
            c => c.to_string(),
        }).collect();
        return (edge.display().to_string(), vec![format!("file:///{url}#page={n}")]);
    }
    ("explorer.exe".into(), vec![full])
}

impl App {
    pub fn new(ctx: Arc<Ctx>, rt: tokio::runtime::Handle, tx: mpsc::Sender<Msg>, opts: Opts) -> App {
        let pairs = ctx.engine.all_conflicts().unwrap_or_default();
        let conflicted = pairs.iter().flat_map(|(a, b)| [a.fact_id.clone(), b.fact_id.clone()]).collect();
        let enrich = opts.enrich;
        let history = std::fs::read_to_string(&opts.questions).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()).unwrap_or_default();
        let mut app = App {
            stats: ctx.engine.stats(),
            docs: load_docs(&ctx),
            passes: load_passes(&opts.eval),
            summary: load_summary(&opts.summary),
            sec_sel: 0,
            bullet_sel: 0,
            ctx,
            rt,
            tx,
            corpus: opts.corpus,
            quit: false,
            tab: Tab::Ask,
            mode: Mode::Insert,
            help: false,
            status: None,
            started: Instant::now(),
            input: String::new(),
            history,
            hist_pos: None,
            deadline_ms: opts.deadline_ms,
            run: None,
            claim_sel: 0,
            cite_sel: 0,
            query: String::new(),
            facts: Vec::new(),
            fact_sel: 0,
            conflicted,
            pairs,
            pair_sel: 0,
            filter: String::new(),
            doc_sel: 0,
            page_sel: 0,
            pass_sel: 0,
            viewer: Viewer::default(),
            viewer_b: Viewer::default(),
            prompt: None,
            job: None,
            workspace: opts.workspace,
            summary_path: opts.summary,
            llm_url: opts.llm_url,
            llm_slots: opts.llm_slots,
        };
        if enrich {
            app.start_enrich();
        }
        app
    }

    pub fn flash(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), Instant::now()));
    }

    pub fn shown_docs(&self) -> Vec<&Doc> {
        let f = self.filter.to_lowercase();
        self.docs.iter().filter(|d| f.is_empty() || d.title.to_lowercase().contains(&f) || d.id.to_lowercase().contains(&f)).collect()
    }

    pub fn msg(&mut self, m: Msg) {
        let e = match m {
            Msg::Rt(e) => e,
            Msg::Add(n) => {
                if matches!(n.stage, add::Stage::FirstSummary | add::Stage::Summary) && n.frac == Some(1.0) {
                    self.summary = load_summary(&self.summary_path);
                }
                if let Some(j) = &mut self.job {
                    (j.stage, j.frac, j.line) = (n.stage, n.frac, n.text);
                }
                return;
            }
            Msg::Added(Ok((r, engine))) => {
                self.reload(engine);
                let skipped = if r.skipped.is_empty() { String::new() } else { format!(" · {} unreadable", r.skipped.len()) };
                self.flash(format!("ready for questions: {} pages ({} scanned) in {:.0}s{skipped} · ledger and summary continue in the background", r.pages, r.scanned, r.secs));
                return;
            }
            Msg::Enriched(Ok((e, engine))) => {
                self.job = None;
                self.reload(engine);
                self.flash(format!("ledger and summary ready: {} narrative facts, {} in all · {}", e.narrative, e.facts, e.summary));
                return;
            }
            Msg::Added(Err(e)) | Msg::Enriched(Err(e)) => {
                if let Some(j) = &mut self.job {
                    j.error = Some(e);
                }
                return;
            }
        };
        let first_claim = matches!(e, Event::Claim(_)) && self.run.as_ref().is_some_and(|r| r.claims.is_empty());
        if let Some(r) = &mut self.run {
            r.apply(e);
        }
        if first_claim {
            self.claim_sel = 0;
            self.cite_sel = 0;
        }
        self.sync();
    }

    /// Swaps in a freshly built engine; questions already running keep the old one.
    fn reload(&mut self, engine: Box<engine::Engine>) {
        let ctx = Arc::new(Ctx { engine: Arc::from(engine), llm: self.ctx.llm.clone(), verifier: self.ctx.verifier.clone(), cfg: self.ctx.cfg.clone() });
        self.pairs = ctx.engine.all_conflicts().unwrap_or_default();
        self.conflicted = self.pairs.iter().flat_map(|(a, b)| [a.fact_id.clone(), b.fact_id.clone()]).collect();
        self.stats = ctx.engine.stats();
        self.docs = load_docs(&ctx);
        self.summary = load_summary(&self.summary_path);
        self.ctx = ctx;
        (self.doc_sel, self.page_sel, self.pair_sel, self.sec_sel, self.bullet_sel) = (0, 0, 0, 0, 0);
        (self.viewer, self.viewer_b) = (Viewer::default(), Viewer::default());
        self.sync();
    }

    fn start_add(&mut self) {
        let input = self.prompt.clone().unwrap_or_default();
        let sources = match add::sources(&input) {
            Ok(s) => s,
            Err(e) => return self.flash(e),
        };
        self.prompt = None;
        self.job = Some(AddJob { started: Instant::now(), stage: add::Stage::Copy, frac: None, line: "starting".into(), error: None });
        let (ws, tx, llm, slots) = (self.workspace.clone(), self.tx.clone(), self.llm_url.clone(), self.llm_slots);
        std::thread::spawn(move || {
            let note_tx = tx.clone();
            let r = add::run(&ws, &sources, |n| {
                let _ = note_tx.send(Msg::Add(n));
            })
            .and_then(|r| Ok((r, Box::new(engine::Engine::open(&ws.join("index"))?))))
            .map_err(|e| format!("{e:#}"));
            let ok = r.is_ok();
            let _ = tx.send(Msg::Added(r));
            if ok {
                enrich_into(&ws, &llm, slots, &tx);
            }
        });
    }

    /// The background half alone: narrative facts, contradictions, index, summary.
    fn start_enrich(&mut self) {
        self.job = Some(AddJob { started: Instant::now(), stage: add::Stage::Narrative, frac: None, line: "starting".into(), error: None });
        let (ws, tx, llm, slots) = (self.workspace.clone(), self.tx.clone(), self.llm_url.clone(), self.llm_slots);
        std::thread::spawn(move || enrich_into(&ws, &llm, slots, &tx));
    }

    /// Bracketed paste, which is also what a file dragged onto the terminal arrives as.
    pub fn paste(&mut self, text: &str) {
        let text = text.trim_end_matches(['\n', '\r']);
        if let Some(p) = &mut self.prompt {
            p.push_str(text);
        } else if self.mode == Mode::Insert {
            self.input_mut().push_str(&text.replace(['\n', '\r'], " "));
            self.edited();
        }
    }

    fn key_prompt(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(p) = &mut self.prompt else { return };
        match k.code {
            KeyCode::Esc => self.prompt = None,
            KeyCode::Enter => self.start_add(),
            KeyCode::Tab => *p = add::complete(p),
            KeyCode::Backspace => _ = p.pop(),
            KeyCode::Char('u') if ctrl => p.clear(),
            KeyCode::Char(c) if !ctrl => p.push(c),
            _ => {}
        }
    }

    fn open_prompt(&mut self) {
        match &self.job {
            Some(j) if j.error.is_none() => self.flash("still adding the last batch"),
            _ => {
                self.job = None;
                self.tab = Tab::Library;
                self.mode = Mode::Normal;
                self.prompt = Some(String::new());
            }
        }
    }

    fn submit(&mut self) {
        let q = self.input.trim().to_string();
        if q.is_empty() || self.run.as_ref().is_some_and(|r| r.done.is_none()) {
            return;
        }
        self.history.retain(|h| h != &q);
        self.history.push(q.clone());
        self.hist_pos = None;
        let deadline = Duration::from_millis(self.deadline_ms);
        self.run = Some(Run::new(&q, deadline));
        self.claim_sel = 0;
        self.cite_sel = 0;
        self.mode = Mode::Normal;
        let (ctx, tx) = (self.ctx.clone(), self.tx.clone());
        self.rt.spawn(async move {
            let (etx, mut erx) = tokio::sync::mpsc::channel(256);
            let fwd = tokio::spawn(async move {
                while let Some(e) = erx.recv().await {
                    if tx.send(Msg::Rt(e)).is_err() {
                        break;
                    }
                }
            });
            ask(&ctx, &q, deadline, etx).await;
            let _ = fwd.await;
        });
        self.sync();
    }

    fn search_ledger(&mut self) {
        self.facts = if self.query.trim().is_empty() { Vec::new() } else { self.ctx.engine.ledger_browse(&self.query, 200).unwrap_or_default() };
        self.fact_sel = 0;
    }

    /// Point the viewer(s) at whatever the current tab has selected.
    pub fn sync(&mut self) {
        let ctx = self.ctx.clone();
        match self.tab {
            Tab::Ask => {
                let c = self.run.as_ref().and_then(|r| r.claims.get(self.claim_sel));
                let (id, text) = c.map_or((None, ""), |c| (c.page_ids.get(self.cite_sel).map(String::as_str), c.text.as_str()));
                self.viewer.show(&ctx, id, text);
            }
            Tab::Summary => {
                let b = self.summary.as_ref().and_then(|s| s.sections().get(self.sec_sel).and_then(|x| x.bullets.get(self.bullet_sel)));
                self.viewer.show(&ctx, b.and_then(|b| b.page_ids.first()).map(String::as_str), b.map_or("", |b| b.text.as_str()));
            }
            Tab::Ledger => {
                let f = self.facts.get(self.fact_sel);
                self.viewer.show(&ctx, f.map(|f| f.page_id.as_str()), f.map_or("", |f| f.quote.as_str()));
            }
            Tab::Conflicts => {
                let p = self.pairs.get(self.pair_sel);
                self.viewer.show(&ctx, p.map(|p| p.0.page_id.as_str()), p.map_or("", |p| p.0.quote.as_str()));
                self.viewer_b.show(&ctx, p.map(|p| p.1.page_id.as_str()), p.map_or("", |p| p.1.quote.as_str()));
            }
            Tab::Library => {
                let id = self.shown_docs().get(self.doc_sel).and_then(|d| d.pages.get(self.page_sel)).cloned();
                self.viewer.show(&ctx, id.as_deref(), "");
            }
            Tab::Eval => {}
        }
    }

    fn list_len(&self) -> usize {
        match self.tab {
            Tab::Ask => self.run.as_ref().map_or(0, |r| r.claims.len()),
            Tab::Summary => self.summary.as_ref().map_or(0, |s| s.sections().len()),
            Tab::Ledger => self.facts.len(),
            Tab::Conflicts => self.pairs.len(),
            Tab::Library => self.shown_docs().len(),
            Tab::Eval => self.passes.len(),
        }
    }

    fn sel_mut(&mut self) -> &mut usize {
        match self.tab {
            Tab::Ask => &mut self.claim_sel,
            Tab::Summary => &mut self.sec_sel,
            Tab::Ledger => &mut self.fact_sel,
            Tab::Conflicts => &mut self.pair_sel,
            Tab::Library => &mut self.doc_sel,
            Tab::Eval => &mut self.pass_sel,
        }
    }

    fn move_sel(&mut self, d: isize) {
        let n = self.list_len();
        if n == 0 {
            return;
        }
        let s = self.sel_mut();
        *s = (*s as isize + d).clamp(0, n as isize - 1) as usize;
        self.cite_sel = 0;
        self.page_sel = 0;
        self.bullet_sel = 0;
    }

    /// ←/→: next citation of the selected claim, next summary bullet, or next page of the selected document.
    fn step(&mut self, d: isize) {
        let n = match self.tab {
            Tab::Ask => self.run.as_ref().and_then(|r| r.claims.get(self.claim_sel)).map_or(0, |c| c.page_ids.len()),
            Tab::Summary => self.summary.as_ref().and_then(|s| s.sections().get(self.sec_sel).map(|x| x.bullets.len())).unwrap_or(0),
            Tab::Library => self.shown_docs().get(self.doc_sel).map_or(0, |d| d.pages.len()),
            _ => 0,
        };
        let s = match self.tab {
            Tab::Ask => &mut self.cite_sel,
            Tab::Summary => &mut self.bullet_sel,
            _ => &mut self.page_sel,
        };
        if n > 0 {
            *s = (*s as isize + d).rem_euclid(n as isize) as usize;
        }
    }

    fn scroll(&mut self, d: i32) {
        for v in [&mut self.viewer, &mut self.viewer_b] {
            v.scroll = (v.scroll as i32 + d).max(0) as u16;
        }
    }

    fn open_pdf(&mut self) {
        let Some(p) = &self.viewer.page else { return self.flash("no page selected") };
        if p.source_path.split(['/', '\\']).any(|c| c == "..") {
            return;
        }
        let path = self.corpus.join(&p.source_path);
        let n = p.page_no.to_string();
        let have = |bin: &str| std::env::var_os("PATH").is_some_and(|ps| std::env::split_paths(&ps).any(|d| d.join(bin).is_file()));
        #[cfg(windows)]
        let (bin, args) = windows_viewer(&path, &n, have);
        #[cfg(not(windows))]
        let url = format!("file://{}#page={n}", std::fs::canonicalize(&path).unwrap_or(path.clone()).display());
        #[cfg(not(windows))]
        let (bin, args): (&str, Vec<String>) = if have("zathura") {
            ("zathura", vec!["-P".into(), n.clone(), path.display().to_string()])
        } else if have("okular") {
            ("okular", vec!["-p".into(), n.clone(), path.display().to_string()])
        } else if have("evince") {
            ("evince", vec!["-i".into(), n.clone(), path.display().to_string()])
        } else if let Some(b) = ["firefox", "chromium", "google-chrome-stable", "brave"].into_iter().find(|b| have(b)) {
            (b, vec![url]) // browsers' PDF viewers honour #page=N
        } else {
            ("xdg-open", vec![path.display().to_string()])
        };
        let ok = std::process::Command::new(&bin).args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok();
        self.flash(if ok { format!("opened {} p.{n} in {bin}", p.doc_id) } else { format!("could not start {bin}") });
    }

    pub fn mouse(&mut self, m: MouseEvent) {
        match m.kind {
            MouseEventKind::ScrollDown => self.scroll(3),
            MouseEventKind::ScrollUp => self.scroll(-3),
            _ => {}
        }
    }

    fn input_mut(&mut self) -> &mut String {
        match self.tab {
            Tab::Ledger => &mut self.query,
            Tab::Library => &mut self.filter,
            _ => &mut self.input,
        }
    }

    fn edited(&mut self) {
        match self.tab {
            Tab::Ledger => self.search_ledger(),
            Tab::Library => {
                self.doc_sel = 0;
                self.page_sel = 0;
            }
            _ => {}
        }
    }

    pub fn key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && k.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.help {
            self.help = false;
            return;
        }
        if self.prompt.is_some() {
            return self.key_prompt(k, ctrl);
        }
        match k.code {
            KeyCode::Tab => return self.goto((self.tab_idx() + 1) % TABS.len()),
            KeyCode::BackTab => return self.goto((self.tab_idx() + TABS.len() - 1) % TABS.len()),
            _ => {}
        }
        if self.mode == Mode::Insert {
            self.key_insert(k, ctrl);
        } else {
            self.key_normal(k);
        }
        self.sync();
    }

    fn tab_idx(&self) -> usize {
        TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0)
    }

    fn goto(&mut self, i: usize) {
        self.tab = TABS[i].0;
        self.mode = match self.tab {
            Tab::Ask => if self.run.is_none() { Mode::Insert } else { Mode::Normal },
            Tab::Ledger => if self.query.is_empty() { Mode::Insert } else { Mode::Normal },
            _ => Mode::Normal,
        };
        self.sync();
    }

    fn key_insert(&mut self, k: KeyEvent, ctrl: bool) {
        match k.code {
            KeyCode::Esc => self.mode = Mode::Normal,
            KeyCode::Enter => match self.tab {
                Tab::Ask => self.submit(),
                _ => self.mode = Mode::Normal,
            },
            KeyCode::Up if self.tab == Tab::Ask && !self.history.is_empty() => {
                let i = self.hist_pos.map_or(self.history.len() - 1, |i| i.saturating_sub(1));
                self.hist_pos = Some(i);
                self.input = self.history[i].clone();
            }
            KeyCode::Down if self.tab == Tab::Ask => {
                self.hist_pos = self.hist_pos.map(|i| i + 1).filter(|&i| i < self.history.len());
                self.input = self.hist_pos.map(|i| self.history[i].clone()).unwrap_or_default();
            }
            KeyCode::Up => self.move_sel(-1),
            KeyCode::Down => self.move_sel(1),
            KeyCode::Char('u') if ctrl => {
                self.input_mut().clear();
                self.edited();
            }
            KeyCode::Char('w') if ctrl => {
                let s = self.input_mut();
                let keep = s.trim_end().rfind(' ').map_or(0, |i| i + 1);
                s.truncate(keep);
                self.edited();
            }
            KeyCode::Backspace => {
                self.input_mut().pop();
                self.edited();
            }
            // `/` is the "search" key; in a box that is already focused and empty it would only become part of the query.
            KeyCode::Char('/') if self.input_mut().is_empty() => {}
            KeyCode::Char(c) if !ctrl => {
                self.input_mut().push(c);
                self.edited();
            }
            _ => {}
        }
    }

    fn key_normal(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('a') => self.open_prompt(),
            KeyCode::Esc if self.job.as_ref().is_some_and(|j| j.error.is_some()) => self.job = None,
            KeyCode::Char(c @ '1'..='6') => self.goto(c as usize - '1' as usize),
            KeyCode::Char('/') | KeyCode::Char('i') if matches!(self.tab, Tab::Ask | Tab::Ledger | Tab::Library) => self.mode = Mode::Insert,
            KeyCode::Char('j') | KeyCode::Down => self.move_sel(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_sel(-1),
            KeyCode::Char('l') | KeyCode::Right => self.step(1),
            KeyCode::Char('h') | KeyCode::Left => self.step(-1),
            KeyCode::Char(']') => self.step(10),
            KeyCode::Char('[') => self.step(-10),
            KeyCode::Char('J') | KeyCode::PageDown => self.scroll(10),
            KeyCode::Char('K') | KeyCode::PageUp => self.scroll(-10),
            KeyCode::Char('g') => self.scroll(-i32::from(u16::MAX)),
            KeyCode::Char('o') => self.open_pdf(),
            KeyCode::Char('+') | KeyCode::Char('=') if self.tab == Tab::Ask => {
                self.deadline_ms = (self.deadline_ms + 5000).min(120_000);
                self.flash(format!("deadline {} s", self.deadline_ms / 1000));
            }
            KeyCode::Char('-') if self.tab == Tab::Ask => {
                self.deadline_ms = self.deadline_ms.saturating_sub(5000).max(5000);
                self.flash(format!("deadline {} s", self.deadline_ms / 1000));
            }
            KeyCode::Enter if self.tab == Tab::Ask => self.mode = Mode::Insert,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use runtime::answer::{Timings, Verdict};

    #[test]
    fn summary_reads_the_contract_and_lists_the_overview_first() {
        let b = r#"{"text": "x", "fact_ids": ["f"], "page_ids": ["d:p1"], "verdict": "verified", "score": 0.9}"#;
        let json = format!(r#"{{"generated_at": "t", "page_count": 1, "fact_count": 1, "corpus": {{"title": "Across all filings", "bullets": [{b}]}},
            "documents": [{{"doc_id": "d", "title": "D", "bullets": [{b}]}}, {{"doc_id": "e", "title": "E", "bullets": []}}]}}"#);
        let s: Summary = serde_json::from_str(&json).unwrap();
        let titles: Vec<&str> = s.sections().iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["Across all filings", "D"]);
        assert_eq!(s.corpus.bullets[0].verdict, Verdict::Verified);
        assert!(!s.corpus.bullets[0].conflict, "older summaries carry no conflict flag");
        let c: Bullet = serde_json::from_str(r#"{"text": "x", "page_ids": ["d:p1"], "verdict": "unverified", "conflict": true}"#).unwrap();
        assert!(c.conflict);
    }

    #[test]
    fn verdicts_land_on_the_claim_they_name() {
        let mut r = Run::new("q", Duration::from_secs(20));
        r.apply(Event::Claim(Claim::new("a", vec!["d:p1".into()])));
        r.apply(Event::Claim(Claim::new("b", vec!["d:p2".into()])));
        r.apply(Event::Verdict { index: 1, verdict: Verdict::Verified, score: 0.9 });
        assert_eq!(r.claims[0].verdict, None);
        assert_eq!(r.claims[1].verdict, Some(Verdict::Verified));
    }

    #[test]
    fn done_replaces_streamed_claims_and_freezes_the_clock() {
        let mut r = Run::new("q", Duration::from_secs(20));
        r.apply(Event::Hits { page_ids: vec!["d:p1".into(), "d:p1".into(), "d:p2".into()] });
        assert_eq!(r.pages_seen.len(), 2);
        r.apply(Event::Claim(Claim::new("draft", vec![])));
        let a = Answer { question: "q".into(), deadline_ms: 20_000, elapsed_ms: 7_400, status: Status::Complete, claims: vec![Claim::new("final", vec![])], conflicts: vec![], timings_ms: Timings::default(), trace: vec![] };
        r.apply(Event::Done(a));
        assert_eq!(r.claims[0].text, "final");
        assert_eq!(r.elapsed(), Duration::from_millis(7_400));
        assert_eq!(r.phase, "complete");
    }
}
