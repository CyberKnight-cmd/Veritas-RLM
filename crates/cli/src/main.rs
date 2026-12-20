use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use cli::config::Config;
use runtime::answer::Claim;
use runtime::ask::{ask, Ctx, RuntimeCfg};
use runtime::llm::LlmClient;
use runtime::verify::Verifier;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "veritas", about = "Page-cited answers over large document sets")]
struct Cli {
    /// Config file (flags override it).
    #[arg(long, global = true, default_value = "veritas.toml")]
    config: PathBuf,
    #[arg(long, global = true)]
    index: Option<PathBuf>,
    #[arg(long, global = true)]
    llm: Option<String>,
    /// Folder holding one document set: corpus/, index/, summary.json (default: data/).
    #[arg(long, global = true)]
    workspace: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build Tantivy + USearch + page store (+ facts) indexes.
    Index {
        #[arg(long, required_unless_present = "facts_only")]
        pages: Option<PathBuf>,
        #[arg(long)]
        facts: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// Rebuild only the ledger index in an existing --out (no re-embedding).
        #[arg(long, requires = "facts")]
        facts_only: bool,
    },
    /// Answer one question.
    Ask {
        question: String,
        /// e.g. 20s or 20000ms
        #[arg(long)]
        deadline: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Verify claims.jsonl (one {text, page_ids} per line) into verdicts.jsonl.
    Verify {
        #[arg(long = "in")]
        input: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Terminal app: ask with a live deadline, read cited pages, browse ledger, contradictions, library, eval.
    Tui,
    /// Add PDFs (digital or scanned; files or folders) to the workspace and rebuild it.
    Add {
        #[arg(required = true)]
        paths: Vec<String>,
    },
    /// Make a workspace from PDFs (files or folders), process them, then open the terminal app on it.
    Open {
        #[arg(required = true)]
        paths: Vec<String>,
        /// Workspace name under data/workspaces/ (default: the first file or folder's name).
        #[arg(long)]
        name: Option<String>,
    },
    /// HTTP/SSE API.
    Serve {
        #[arg(long, default_value_t = 7070)]
        port: u16,
    },
}

fn parse_duration(s: &str) -> Result<Duration> {
    let s = s.trim();
    Ok(match s.strip_suffix("ms") {
        Some(n) => Duration::from_millis(n.parse()?),
        None => Duration::from_secs_f64(s.trim_end_matches('s').parse()?),
    })
}

fn verifier(cfg: &Config) -> Option<Arc<Verifier>> {
    match Verifier::load(&cfg.minicheck_dir, cfg.tau) {
        Ok(v) => Some(Arc::new(v)),
        Err(e) => {
            eprintln!("warning: verifier not loaded ({e}); claims will be marked unverified");
            None
        }
    }
}

/// Adds `paths` to the workspace, then, given a config, enriches it (narrative facts and the summary).
fn add(ws: &std::path::Path, paths: &[String], enrich_with: Option<&Config>) -> Result<()> {
    let sources: Vec<PathBuf> = paths.iter().map(|p| cli::add::expand(p)).collect();
    println!("workspace {}", ws.display());
    let r = cli::add::run(ws, &sources, |n| {
        let label = cli::add::STAGES.iter().find(|(s, _)| *s == n.stage).map_or("", |(_, l)| l);
        println!("  {label:<30} {}", n.text);
    })?;
    for s in &r.skipped {
        println!("  could not read {s}");
    }
    println!("ready for questions: {} pages ({} scanned) from {} files, {} facts, in {:.0}s", r.pages, r.scanned, r.files, r.facts, r.secs);
    let Some(cfg) = enrich_with else { return Ok(()) };
    // The model server is started only now, so OCR above has the GPU to itself: in a stress run, OCR beside a
    // loaded server managed about a third of its usual pages per minute.
    let enriched = ensure_llm(cfg).and_then(|()| {
        cli::add::enrich(ws, &cfg.llm_url, cfg.llm_slots, |n| {
            let label = cli::add::STAGES.iter().find(|(s, _)| *s == n.stage).map_or("", |(_, l)| l);
            println!("  {label:<30} {}", n.text);
        })
    });
    match enriched {
        Ok(e) => println!("ledger and summary ready: {} narrative facts, {} in all, in {:.0}s", e.narrative, e.facts, e.secs),
        // The searchable half is done; a missing model server only costs the enrichment.
        Err(e) => println!("skipped narrative facts and summary: {e:#}"),
    }
    Ok(())
}

async fn tui(cfg: &Config, enrich: bool) -> Result<()> {
    let workspace = cli::add::workspace_of(&cfg.index_dir);
    let opts = cli::tui::Opts { deadline_ms: cfg.deadline_ms, corpus: cfg.corpus_dir.clone(), eval: cfg.eval_dir.clone(), questions: if workspace == std::path::Path::new("data") { "demo/questions.txt".into() } else { workspace.join("questions.txt") }, summary: cfg.summary_path.clone(), log: "data/tui.log".into(), workspace, llm_url: cfg.llm_url.clone(), llm_slots: cfg.llm_slots, enrich };
    let ctx = Arc::new(context(cfg).await?);
    tokio::task::spawn_blocking(move || cli::tui::run(ctx, opts)).await?
}

/// True when an HTTP server at `url` answers `/health` with 200 (llama-server says 503 while loading).
fn llm_healthy(url: &str) -> bool {
    use std::io::{Read, Write};
    let host = url.trim_start_matches("http://").trim_end_matches('/');
    let Some(addr) = std::net::ToSocketAddrs::to_socket_addrs(host).ok().and_then(|mut a| a.next()) else { return false };
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(1)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut head = [0u8; 16];
    s.write_all(format!("GET /health HTTP/1.0\r\nHost: {host}\r\n\r\n").as_bytes()).is_ok()
        && s.read(&mut head).is_ok_and(|n| String::from_utf8_lossy(&head[..n]).contains(" 200"))
}

/// On Windows a new process inherits every inheritable handle of its parent, not only the stdio it is given. When
/// a script runs veritas with its output piped (demo/check.py, demo/eval.py), this process's stdout and stderr are
/// such handles, so a model server started here held the script's pipe open for as long as it ran: veritas exited,
/// but the script never saw its output end and waited forever. Children are unaffected by clearing the flag: Rust
/// hands each one inheritable copies of exactly the handles it is given.
#[cfg(windows)]
fn keep_stdio_from_children() {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 0x1;
    // STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE are -10, -11, -12 as DWORD.
    for which in [-10i32, -11, -12] {
        // SAFETY: GetStdHandle has no preconditions; SetHandleInformation is only given a handle it returned, and a
        // null or INVALID_HANDLE_VALUE (-1, no such stream) is skipped. A failure leaves the flag as it was.
        unsafe {
            let h = GetStdHandle(which as u32);
            if !h.is_null() && h as isize != -1 {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

#[cfg(not(windows))]
fn keep_stdio_from_children() {} // Unix: Rust opens every descriptor close-on-exec and gives the child only 0-2

/// Starts llama-server when nothing answers at `llm_url` and `veritas.toml` says where it and the model are.
fn ensure_llm(cfg: &Config) -> Result<()> {
    if llm_healthy(&cfg.llm_url) {
        return Ok(());
    }
    let (Some(bin), Some(model)) = (&cfg.llama_server, &cfg.model) else {
        eprintln!("warning: no model server at {}; set llama_server and model in veritas.toml and veritas starts it for you", cfg.llm_url);
        return Ok(());
    };
    let port = cfg.llm_url.rsplit(':').next().unwrap_or("8080").trim_end_matches('/');
    let log = std::fs::File::create("data/llama.log")?;
    keep_stdio_from_children();
    // Default llama_args give 16k context split over the slots: 8k each at 2 slots fits the largest prompts (~4.7k);
    // 32k left a 6 GB card no room for the verifier, which then ran on the CPU and pushed answers to the deadline.
    std::process::Command::new(bin)
        .args(["-m", &model.display().to_string(), "-np", &cfg.llm_slots.to_string(), "--port", port])
        .args(&cfg.llama_args)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()
        .with_context(|| format!("starting {}", bin.display()))?;
    eprint!("starting the model server");
    for _ in 0..180 {
        if llm_healthy(&cfg.llm_url) {
            eprintln!(" ready");
            return Ok(());
        }
        eprint!(".");
        std::thread::sleep(Duration::from_secs(1));
    }
    anyhow::bail!("the model server did not come up in 3 minutes; see data/llama.log")
}

async fn context(cfg: &Config) -> Result<Ctx> {
    ensure_llm(cfg)?;
    let engine = Arc::new(engine::Engine::open(&cfg.index_dir)?);
    let llm = LlmClient::new(&cfg.llm_url);
    let decode_tok_s = llm.measure_decode_tok_s().await.unwrap_or_else(|e| {
        eprintln!("warning: decode speed not measured ({e}); assuming 45 tok/s");
        45.0
    });
    let rt = RuntimeCfg { slots: cfg.slots, tau: cfg.tau, decode_tok_s, root_turns: cfg.planner_turns, direct_pages: cfg.direct_pages, ..Default::default() };
    Ok(Ctx { engine, llm, verifier: verifier(cfg), cfg: rt })
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = Config::load(&cli.config)?;
    if let Some(i) = cli.index {
        cfg.index_dir = i;
    }
    if let Some(l) = cli.llm {
        cfg.llm_url = l;
    }
    if let Some(w) = &cli.workspace {
        cfg.at_workspace(w);
    }
    std::env::set_var("VERITAS_EMBED_CACHE", &cfg.embed_cache_dir);
    std::env::set_var("VERITAS_EMBED_MODEL", &cfg.embed_model);

    match cli.cmd {
        Cmd::Index { pages, facts, out, facts_only } => match (facts_only, pages, facts) {
            (true, _, Some(f)) => {
                let t = std::time::Instant::now();
                let n = engine::Engine::build_facts(&f, &out)?;
                println!("indexed {n} facts in {:.1}s -> {}", t.elapsed().as_secs_f32(), out.display());
            }
            (_, Some(p), facts) => {
                let s = engine::Engine::build(&p, facts.as_deref(), &out)?;
                println!("indexed {} pages, {} facts in {:.1}s -> {}", s.pages, s.facts, s.secs, out.display());
            }
            _ => anyhow::bail!("--pages is required unless --facts-only"),
        },
        Cmd::Ask { question, deadline, json } => {
            let ctx = context(&cfg).await?;
            let d = deadline.as_deref().map(parse_duration).transpose()?.unwrap_or(Duration::from_millis(cfg.deadline_ms));
            let (tx, mut rx) = tokio::sync::mpsc::channel(256);
            tokio::spawn(async move { while rx.recv().await.is_some() {} });
            let a = ask(&ctx, &question, d, tx).await;
            if json {
                println!("{}", serde_json::to_string_pretty(&a)?);
            } else {
                println!("{:?} in {} ms (deadline {} ms)", a.status, a.elapsed_ms, a.deadline_ms);
                if a.claims.is_empty() && a.status != runtime::answer::Status::Error {
                    println!("No supported answer found in the ledger or the pages read."); // as the TUI says
                }
                for c in &a.claims {
                    println!("- {} [{}] ({:?} {:.2})", c.text, c.page_ids.join(", "), c.verdict.unwrap(), c.score.unwrap_or(0.0));
                }
                for c in &a.conflicts {
                    println!("! conflict: {} [{}] vs {} [{}]", c.claim_a, c.page_a, c.claim_b, c.page_b);
                }
                println!("timings: {:?}", a.timings_ms);
            }
        }
        Cmd::Verify { input, out } => {
            let engine = engine::Engine::open(&cfg.index_dir)?;
            // Only background work (summaries) calls this: stay off the GPU the app's questions need.
            let v = Verifier::load_cpu(&cfg.minicheck_dir, cfg.tau)?;
            let mut claims: Vec<Claim> = engine::load_jsonl(&input)?;
            v.verify(&engine, &mut claims)?;
            let mut f = std::io::BufWriter::new(std::fs::File::create(&out)?);
            for c in &claims {
                writeln!(f, "{}", serde_json::to_string(c)?)?;
            }
            println!("verified {} claims -> {}", claims.len(), out.display());
        }
        Cmd::Tui => tui(&cfg, false).await?,
        Cmd::Add { paths } => add(&cli::add::workspace_of(&cfg.index_dir), &paths, Some(&cfg))?,
        Cmd::Open { paths, name } => {
            if cli.workspace.is_none() {
                let first = cli::add::expand(&paths[0]);
                let name = name.unwrap_or_else(|| first.file_stem().map_or("docs".into(), |n| n.to_string_lossy().into_owned()));
                cfg.at_workspace(&PathBuf::from("data/workspaces").join(name));
            }
            // The searchable half runs here; the app finishes the ledger and summary in the background.
            add(&cli::add::workspace_of(&cfg.index_dir), &paths, None)?;
            tui(&cfg, true).await?;
        }
        Cmd::Serve { port } => {
            let deadline = cfg.deadline_ms;
            let dirs = cli::serve::Dirs { corpus: cfg.corpus_dir.clone(), eval: cfg.eval_dir.clone(), summary: cfg.summary_path.clone() };
            let app = cli::serve::app(Arc::new(context(&cfg).await?), deadline, dirs);
            let l = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
            println!("veritas serve on http://127.0.0.1:{port}");
            axum::serve(l, app).await?;
        }
    }
    Ok(())
}
