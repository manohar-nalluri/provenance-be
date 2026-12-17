//! Write rules of the single upsert (not applied by the Initial Upload, repo ADR 0003).
//!
//! Pure functions over the stored ADR and the incoming fields, so the rules are
//! easy to extend (Supersede is ticket 05) without touching HTTP or MongoDB code.

use super::{model::Status, upsert::AdrInput};
use crate::error::ApiError;

/// Checks that `input` may be written over `existing` (or created, when `None`).
pub fn check_write(
    adr_id: &str,
    existing: Option<&super::model::AdrDoc>,
    input: &AdrInput,
) -> Result<(), ApiError> {
    match existing {
        None => check_create(adr_id, input),
        Some(stored) => check_update(stored, input),
    }
}

fn check_create(adr_id: &str, input: &AdrInput) -> Result<(), ApiError> {
    if input.supersedes.iter().any(|target| target == adr_id) {
        return Err(ApiError::InvalidSupersedeTarget(
            "an ADR cannot Supersede itself".into(),
        ));
    }
    if input.superseded_by.is_some() {
        return Err(ApiError::SupersededByNotAllowed);
    }
    match input.status {
        Status::Pending | Status::Accepted => Ok(()),
        Status::Rejected | Status::Superseded => Err(ApiError::InvalidInitialStatus(input.status)),
    }
}

fn check_update(stored: &super::model::AdrDoc, input: &AdrInput) -> Result<(), ApiError> {
    // `superseded_by` is server-owned; echoing the stored value back is harmless.
    if input.superseded_by.is_some() && input.superseded_by != stored.superseded_by {
        return Err(ApiError::SupersededByNotAllowed);
    }

    // Supersede happens once, when the ADR is created.
    if input.supersedes != stored.supersedes {
        return Err(ApiError::InvalidSupersedeTarget(
            "`supersedes` cannot change after the ADR is created".into(),
        ));
    }

    if !status_change_allowed(stored.status, input.status) {
        return Err(ApiError::InvalidStatusTransition {
            from: stored.status,
            to: input.status,
        });
    }

    // Only a Pending ADR may have its narrative or Spec edited.
    if stored.status != Status::Pending
        && let Some(field) = locked_field_changed(stored, input)
    {
        return Err(ApiError::AdrLockedField(field));
    }
    Ok(())
}

fn status_change_allowed(from: Status, to: Status) -> bool {
    match from {
        Status::Pending => matches!(to, Status::Pending | Status::Accepted | Status::Rejected),
        Status::Accepted | Status::Rejected | Status::Superseded => from == to,
    }
}

/// Name of the first locked field (narrative or Spec) whose value differs from the stored ADR.
fn locked_field_changed(stored: &super::model::AdrDoc, input: &AdrInput) -> Option<&'static str> {
    [
        ("title", stored.title != input.title),
        (
            "problem_statement",
            stored.problem_statement != input.problem_statement,
        ),
        (
            "decisions_taken",
            stored.decisions_taken != input.decisions_taken,
        ),
        (
            "alternate_decisions",
            stored.alternate_decisions != input.alternate_decisions,
        ),
        ("consequences", stored.consequences != input.consequences),
        ("spec", stored.spec != input.spec),
    ]
    .into_iter()
    .find_map(|(name, changed)| changed.then_some(name))
}
