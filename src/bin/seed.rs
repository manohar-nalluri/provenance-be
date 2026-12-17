//! `cargo run --bin seed -- <email> [project-identifier]`: stores mock ADRs, Specs and Concepts.

use std::process::ExitCode;

use provenance_be::{config::Config, db, seed};

const DEFAULT_PROJECT_IDENTIFIER: &str = "example.com/acme/payments";

#[tokio::main]
async fn main() -> ExitCode {
    // `.env` is optional: real environment variables work too.
    dotenvy::dotenv().ok();
    let (flags, mut arguments): (Vec<String>, Vec<String>) = std::env::args()
        .skip(1)
        .partition(|argument| argument.starts_with("--"));
    let allow_remote = flags.iter().any(|flag| flag == "--allow-remote");
    let mut arguments = arguments.drain(..);
    let Some(user_email) = arguments.next() else {
        eprintln!("usage: seed <sign-in-email> [project-identifier] [--allow-remote]");
        return ExitCode::FAILURE;
    };
    let project_identifier = arguments
        .next()
        .unwrap_or_else(|| DEFAULT_PROJECT_IDENTIFIER.to_owned());

    match run(&user_email, &project_identifier, allow_remote).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run(
    user_email: &str,
    project_identifier: &str,
    allow_remote: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    if !allow_remote && !seed::is_local_mongo_uri(&config.mongo_uri) {
        return Err(
            "MONGO_URI is not a local MongoDB; pass --allow-remote to seed it anyway".into(),
        );
    }
    let database = db::connect(&config.mongo_uri, &config.mongo_db).await?;
    db::ensure_indexes(&database).await?;
    let report = seed::run(&database, user_email, project_identifier).await?;
    println!(
        "seeded {} ADRs, {} Specs, {} Concepts into {project_identifier} for {user_email}",
        report.adrs, report.specs, report.concepts
    );
    Ok(())
}
