use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "veritas", about = "Page-cited answers over large document sets")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build Tantivy + USearch + page store (+ facts) indexes.
    Index {
        #[arg(long)]
        pages: PathBuf,
        #[arg(long)]
        facts: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Index { pages, facts, out } => {
            let s = engine::Engine::build(&pages, facts.as_deref(), &out)?;
            println!("indexed {} pages, {} facts in {:.1}s -> {}", s.pages, s.facts, s.secs, out.display());
        }
    }
    Ok(())
}
