//! What an ADR cites: its Spec and its Concepts, checked against the Project on the single
//! upsert (the Initial Upload trusts the client and skips this, repo ADR 0003).

use std::collections::{HashMap, HashSet};

use mongodb::{Database, bson::oid::ObjectId};

use crate::{concepts, error::ApiError, specs};

/// Checks that `spec`, when present, is a well-formed Spec ID of a Spec the Project stores.
pub async fn check_spec(
    db: &Database,
    project_id: ObjectId,
    spec: Option<&str>,
) -> Result<(), ApiError> {
    let Some(spec_id) = spec else {
        return Ok(());
    };
    if !specs::is_valid_spec_id(spec_id) {
        return Err(ApiError::InvalidSpecId(spec_id.to_owned()));
    }
    if specs::find(db, project_id, spec_id).await?.is_none() {
        return Err(ApiError::CitedSpecNotFound(spec_id.to_owned()));
    }
    Ok(())
}

/// Resolves every tag to the Project's Concept Glossary and returns the owning Concepts' names,
/// in first-mention order and de-duplicated, so a tag given as an Alias is stored as its Concept.
/// Tags that name no Concept or Alias are refused together with `unknown_concept`, except tags
/// the stored ADR already has (`stored`, compared after normalization): the Initial Upload stores
/// tags unchecked, and echoing them back must not block an update. Those pass through as sent.
pub async fn canonical_concepts(
    db: &Database,
    project_id: ObjectId,
    tags: &[String],
    stored: &[String],
) -> Result<Vec<String>, ApiError> {
    if tags.is_empty() {
        return Ok(Vec::new());
    }
    // One read of the Glossary rather than one per tag: tag lists are client-sized.
    let glossary = concepts::list_for_project(db, project_id).await?;
    let by_key: HashMap<&str, &str> = glossary
        .iter()
        .flat_map(|c| c.keys.iter().map(|k| (k.as_str(), c.concept.as_str())))
        .collect();

    let stored: HashSet<String> = stored.iter().map(|t| concepts::normalize(t)).collect();
    let mut names = Vec::new();
    let mut unknown = Vec::new();
    let mut seen_names = HashSet::new();
    let mut seen_unknown = HashSet::new();
    let mut seen_kept = HashSet::new();
    for tag in tags {
        let key = concepts::normalize(tag);
        match by_key.get(key.as_str()) {
            Some(&name) => {
                if seen_names.insert(name) {
                    names.push(name.to_owned());
                }
            }
            None if stored.contains(&key) => {
                if seen_kept.insert(key) {
                    names.push(tag.clone());
                }
            }
            None => {
                if seen_unknown.insert(key) {
                    unknown.push(tag.clone());
                }
            }
        }
    }
    if !unknown.is_empty() {
        return Err(ApiError::UnknownConcept(unknown));
    }
    Ok(names)
}
