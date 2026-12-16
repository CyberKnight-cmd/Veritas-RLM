use anyhow::Result;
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

fn add(ws: &std::path::Path, paths: &[String]) -> Result<()> {
    let sources: Vec<PathBuf> = paths.iter().map(|p| cli::add::expand(p)).collect();
    println!("workspace {}", ws.display());
    let r = cli::add::run(ws, &sources, |n| {
        let label = cli::add::STAGES.iter().find(|(s, _)| *s == n.stage).map_or("", |(_, l)| l);
        println!("  {label:<30} {}", n.text);
    })?;
    for s in &r.skipped {
        println!("  could not read {s}");
    }
    println!("ready: {} pages ({} scanned) from {} files, {} facts, in {:.0}s", r.pages, r.scanned, r.files, r.facts, r.secs);
    Ok(())
}

async fn tui(cfg: &Config) -> Result<()> {
    let workspace = cli::add::workspace_of(&cfg.index_dir);
    let opts = cli::tui::Opts { deadline_ms: cfg.deadline_ms, corpus: cfg.corpus_dir.clone(), eval: cfg.eval_dir.clone(), questions: "demo/questions.txt".into(), summary: cfg.summary_path.clone(), log: "data/tui.log".into(), workspace };
    let ctx = Arc::new(context(cfg).await?);
    tokio::task::spawn_blocking(move || cli::tui::run(ctx, opts)).await?
}

async fn context(cfg: &Config) -> Result<Ctx> {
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
            let v = Verifier::load(&cfg.minicheck_dir, cfg.tau)?;
            let mut claims: Vec<Claim> = engine::load_jsonl(&input)?;
            v.verify(&engine, &mut claims)?;
            let mut f = std::io::BufWriter::new(std::fs::File::create(&out)?);
            for c in &claims {
                writeln!(f, "{}", serde_json::to_string(c)?)?;
            }
            println!("verified {} claims -> {}", claims.len(), out.display());
        }
        Cmd::Tui => tui(&cfg).await?,
        Cmd::Add { paths } => add(&cli::add::workspace_of(&cfg.index_dir), &paths)?,
        Cmd::Open { paths, name } => {
            if cli.workspace.is_none() {
                let first = cli::add::expand(&paths[0]);
                let name = name.unwrap_or_else(|| first.file_stem().map_or("docs".into(), |n| n.to_string_lossy().into_owned()));
                cfg.at_workspace(&PathBuf::from("data/workspaces").join(name));
            }
            add(&cli::add::workspace_of(&cfg.index_dir), &paths)?;
            tui(&cfg).await?;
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
