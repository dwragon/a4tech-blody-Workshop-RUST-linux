//! `p91mouse` — command line configurator for the A4Tech Bloody P91.

#![warn(missing_docs)]

mod args;
mod handlers;
mod input;

use clap::Parser;
use tracing::level_filters::LevelFilter;

fn main() {
    let cli = args::Cli::parse();
    init_logging(cli.global.verbose, cli.global.quiet);

    if let Err(error) = handlers::run(cli) {
        let top = error.to_string();
        eprintln!("error: {top}");
        let mut source = std::error::Error::source(&error);
        while let Some(cause) = source {
            let text = cause.to_string();
            // `thiserror` already glues some sources into the top-level message.
            if !top.contains(&text) {
                eprintln!("  caused by: {text}");
            }
            source = cause.source();
        }
        std::process::exit(1);
    }
}

/// `-v`/`-vv`/`-q` with `RUST_LOG` taking precedence.
fn init_logging(verbose: u8, quiet: bool) {
    let fallback = match (verbose, quiet) {
        (0, true) => LevelFilter::ERROR,
        (0, false) => LevelFilter::WARN,
        (1, _) => LevelFilter::DEBUG,
        _ => LevelFilter::TRACE,
    };
    let level = std::env::var("RUST_LOG")
        .ok()
        .and_then(|raw| parse_level(&raw))
        .unwrap_or(fallback);

    let _ = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}

fn parse_level(raw: &str) -> Option<LevelFilter> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(LevelFilter::OFF),
        "error" => Some(LevelFilter::ERROR),
        "warn" | "warning" => Some(LevelFilter::WARN),
        "info" => Some(LevelFilter::INFO),
        "debug" => Some(LevelFilter::DEBUG),
        "trace" => Some(LevelFilter::TRACE),
        _ => None,
    }
}
