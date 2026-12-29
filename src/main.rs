use clap::Parser;
use std::process::ExitCode;
use term_diff::cli::Cli;
use term_diff::git::Repo;
use term_diff::git::comparison::validate_refs;

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let dir = match &cli.dir {
        Some(d) => d.clone(),
        None => std::env::current_dir()?,
    };
    let repo = Repo::discover(&dir)?;
    let explicit = cli.explicit_comparison();
    if let Some(cmp) = &explicit {
        // Fail fast (before taking over the terminal) on unknown revisions.
        validate_refs(&repo, cmp)?;
    }
    term_diff::app::runtime::run(repo, explicit, cli.side_by_side)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("term_diff: {e}");
            ExitCode::from(2)
        }
    }
}
