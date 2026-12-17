//! Writes the generated OpenAPI document to `openapi.json` (or the path given as the first argument).
//!
//! Regenerate the committed snapshot with: `cargo run --bin gen-openapi`

use std::process::ExitCode;

fn main() -> ExitCode {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "openapi.json".into());
    let json = match provenance_be::app::openapi().to_pretty_json() {
        Ok(json) => json,
        Err(err) => {
            eprintln!("cannot serialize OpenAPI document: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(err) = std::fs::write(&path, format!("{json}\n")) {
        eprintln!("cannot write {path}: {err}");
        return ExitCode::FAILURE;
    }
    println!("wrote {path}");
    ExitCode::SUCCESS
}
