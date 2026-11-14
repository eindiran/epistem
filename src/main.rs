//! The `epistem` command-line tool. The logic is in the library crate.
//!
//! Exit codes: 0 on success, 1 when `epistem check` fails, 2 when a command could not be
//! carried out. `epistem check --agent-hook` exits with 2 where it would exit with 1.

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let cli = epistem::Cli::parse();
    match epistem::run(&cli) {
        Ok(code) => code,
        Err(err) => {
            // The alternate format prints the error and its causes on one line.
            eprintln!("epistem: {:#}", anyhow::Error::new(err));
            ExitCode::from(2)
        }
    }
}
