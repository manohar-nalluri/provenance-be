//! Fills a Project with mock ADRs, Specs and Concepts for trying out Sync conflicts.

pub mod data;

use mongodb::{Database, bson};

use crate::{
    adrs,
    concepts::{self, ConceptInput},
    error::ApiError,
    projects, specs,
};

/// What one seed run wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeedReport {
    pub adrs: usize,
    pub specs: usize,
    pub concepts: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum SeedError {
    #[error("the sign-in email must contain `@`")]
    InvalidEmail,
    #[error("the Project identifier must not be empty")]
    InvalidProjectIdentifier,
    #[error("database error: {0}")]
    Database(#[from] mongodb::error::Error),
    #[error("could not store a Concept: {0}")]
    Concept(#[from] ApiError),
}

/// Stores the mock records in the Project and links `user_email` to it. Safe to run repeatedly:
/// every record is keyed by its ID, so a second run replaces rather than duplicates.
///
/// Args:
///     db: The hub database.
///     user_email: Sign-in email of the User who will Sync the records.
///     project_identifier: Project Identifier (`host/owner/repo`), created if missing.
///
/// Returns:
///     How many ADRs, Specs and Concepts were written.
pub async fn run(
    db: &Database,
    user_email: &str,
    project_identifier: &str,
) -> Result<SeedReport, SeedError> {
    let user_email = user_email.trim();
    if !user_email.contains('@') {
        return Err(SeedError::InvalidEmail);
    }
    let project_identifier = project_identifier.trim();
    if project_identifier.is_empty() {
        return Err(SeedError::InvalidProjectIdentifier);
    }

    let project = projects::find_or_create_project(db, project_identifier).await?;
    projects::ensure_link(db, user_email, project.id).await?;
    let now = bson::DateTime::now();

    let mock_specs = data::specs(project.id, now);
    for spec in &mock_specs {
        specs::overwrite(db, spec).await?;
    }
    for mock in &data::CONCEPTS {
        let aliases: Vec<String> = mock
            .aliases
            .iter()
            .map(|alias| (*alias).to_owned())
            .collect();
        let input = ConceptInput::new(mock.name, &aliases)?;
        concepts::merge(db, project.id, &input, data::SEED_AUTHOR).await?;
    }
    let mock_adrs = data::adrs(project.id, now);
    for adr in &mock_adrs {
        adrs::save(db, adr).await?;
    }

    Ok(SeedReport {
        adrs: mock_adrs.len(),
        specs: mock_specs.len(),
        concepts: data::CONCEPTS.len(),
    })
}

/// Whether every host in a `mongodb://` URI is this machine. `mongodb+srv://` is never local.
///
/// Args:
///     uri: The MongoDB connection string.
///
/// Returns:
///     True only when each listed host is `localhost`, `127.0.0.1` or `::1`.
pub fn is_local_mongo_uri(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("mongodb://") else {
        return false;
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    let hosts = authority
        .rsplit_once('@')
        .map_or(authority, |(_, hosts)| hosts);
    hosts.split(',').all(|entry| {
        let host = match entry.strip_prefix('[') {
            Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
            None => entry.split(':').next().unwrap_or_default(),
        };
        matches!(
            host.to_lowercase().as_str(),
            "localhost" | "127.0.0.1" | "::1"
        )
    })
}
