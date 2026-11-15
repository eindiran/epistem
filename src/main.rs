//! The `epistem` command-line tool. The logic is in the library crate.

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
