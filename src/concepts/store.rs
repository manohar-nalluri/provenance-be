//! MongoDB persistence for Concepts, including create-or-merge under the shared namespace.

use futures_util::TryStreamExt;
use mongodb::{
    Database, IndexModel,
    bson::{self, doc, oid::ObjectId},
    error::{ErrorKind, WriteFailure},
    options::IndexOptions,
};

use super::model::{ConceptDoc, MAX_ALIASES, MAX_NAME_CHARS, display_form, normalize};
use crate::error::ApiError;

pub const CONCEPTS: &str = "concepts";

/// A concurrent writer can win the race for a key between our read and our write; the unique
/// index then refuses the write and we re-read. A few rounds settle any realistic contention.
const MAX_ATTEMPTS: usize = 5;

pub async fn ensure_indexes(db: &Database) -> Result<(), mongodb::error::Error> {
    let concepts = db.collection::<ConceptDoc>(CONCEPTS);
    // Multikey: every name and Alias key is unique across the Project's Concepts.
    concepts
        .create_index(
            IndexModel::builder()
                .keys(doc! { "project_id": 1, "keys": 1 })
                .options(IndexOptions::builder().unique(true).build())
                .build(),
        )
        .await?;
    // Serves Sync.
    concepts
        .create_index(
            IndexModel::builder()
                .keys(doc! { "project_id": 1, "updated_at": 1 })
                .build(),
        )
        .await?;
    Ok(())
}

/// The Concept whose name or any Alias normalizes to the same key as `tag`, if any.
pub async fn resolve(
    db: &Database,
    project_id: ObjectId,
    tag: &str,
) -> Result<Option<ConceptDoc>, mongodb::error::Error> {
    db.collection::<ConceptDoc>(CONCEPTS)
        .find_one(doc! { "project_id": project_id, "keys": normalize(tag) })
        .await
}

/// Every Concept of the Project (the Concept Glossary), ordered by name key.
pub async fn list_for_project(
    db: &Database,
    project_id: ObjectId,
) -> Result<Vec<ConceptDoc>, mongodb::error::Error> {
    let mut concepts: Vec<ConceptDoc> = db
        .collection::<ConceptDoc>(CONCEPTS)
        .find(doc! { "project_id": project_id })
        .await?
        .try_collect()
        .await?;
    concepts.sort_by(|a, b| a.keys[0].cmp(&b.keys[0]));
    Ok(concepts)
}

/// What `merge` did.
#[derive(Debug)]
pub enum MergeOutcome {
    /// No Concept had this name: it was created.
    Created(ConceptDoc),
    /// The Concept existed and gained at least one Alias.
    Merged(ConceptDoc),
    /// The Concept existed and already had every Alias; nothing was written.
    Unchanged(ConceptDoc),
}

/// A Concept name and Aliases, validated and normalized, ready to merge.
#[derive(Debug, Clone)]
pub struct ConceptInput {
    name: String,
    name_key: String,
    /// (display form, key), de-duplicated by key, excluding the name's own key.
    aliases: Vec<(String, String)>,
}

impl ConceptInput {
    /// Validates lengths and the Alias count; 422 on violation.
    pub fn new(name: &str, aliases: &[String]) -> Result<Self, ApiError> {
        let name_key = normalize(name);
        check_length(&name_key).map_err(ApiError::InvalidConceptName)?;
        let mut seen = vec![name_key.clone()];
        let mut normalized = Vec::new();
        for alias in aliases {
            let key = normalize(alias);
            check_length(&key).map_err(ApiError::InvalidAlias)?;
            if !seen.contains(&key) {
                seen.push(key.clone());
                normalized.push((display_form(alias), key));
            }
        }
        if normalized.len() > MAX_ALIASES {
            return Err(ApiError::TooManyAliases);
        }
        Ok(Self {
            name: display_form(name),
            name_key,
            aliases: normalized,
        })
    }

    /// The normalized name followed by every distinct normalized Alias.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.name_key.as_str()).chain(self.aliases.iter().map(|(_, k)| k.as_str()))
    }
}

/// Checks, with one read of the Project's Concepts, that merging every input keeps each Concept
/// within `MAX_ALIASES`: a new Concept counts its own Aliases, an existing one its stored Aliases
/// plus the input's Aliases it lacks. 422 `too_many_aliases` on violation. Writers racing after
/// this check are caught by `merge`.
pub async fn check_alias_limits(
    db: &Database,
    project_id: ObjectId,
    inputs: &[ConceptInput],
) -> Result<(), ApiError> {
    if inputs.is_empty() {
        return Ok(());
    }
    let stored = list_for_project(db, project_id).await?;
    for input in inputs {
        let existing = stored.iter().find(|c| c.keys[0] == input.name_key);
        let new = input
            .aliases
            .iter()
            .filter(|(_, key)| existing.is_none_or(|c| !c.keys.contains(key)))
            .count();
        let total = existing.map_or(0, |c| c.aliases.len()) + new;
        if total > MAX_ALIASES {
            return Err(ApiError::TooManyAliases);
        }
    }
    Ok(())
}

fn check_length(key: &str) -> Result<(), String> {
    let chars = key.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS {
        return Err(format!(
            "`{key}` must be 1-{MAX_NAME_CHARS} characters after normalization"
        ));
    }
    Ok(())
}

/// Creates the Concept, or merges new Aliases into the Concept with the same normalized name.
///
/// A key owned by a different Concept is 409 `alias_taken` and nothing is written. The unique
/// index decides races between concurrent writers; the loser re-reads and gets the answer a
/// later writer would.
pub async fn merge(
    db: &Database,
    project_id: ObjectId,
    input: &ConceptInput,
    email: &str,
) -> Result<MergeOutcome, ApiError> {
    for _ in 0..MAX_ATTEMPTS {
        match try_merge(db, project_id, input, email).await {
            Err(MergeError::Raced) => continue,
            Err(MergeError::Api(err)) => return Err(err),
            Ok(outcome) => return Ok(outcome),
        }
    }
    Err(ApiError::Internal(
        "concept merge kept losing to concurrent writers".into(),
    ))
}

enum MergeError {
    /// The unique index refused the write: someone else took a key since we read.
    Raced,
    Api(ApiError),
}

impl From<mongodb::error::Error> for MergeError {
    fn from(err: mongodb::error::Error) -> Self {
        if is_duplicate_key(&err) {
            Self::Raced
        } else {
            Self::Api(err.into())
        }
    }
}

impl From<ApiError> for MergeError {
    fn from(err: ApiError) -> Self {
        Self::Api(err)
    }
}

fn is_duplicate_key(err: &mongodb::error::Error) -> bool {
    matches!(
        err.kind.as_ref(),
        ErrorKind::Write(WriteFailure::WriteError(e)) if e.code == 11000
    )
}

async fn try_merge(
    db: &Database,
    project_id: ObjectId,
    input: &ConceptInput,
    email: &str,
) -> Result<MergeOutcome, MergeError> {
    let concepts = db.collection::<ConceptDoc>(CONCEPTS);
    let existing = concepts
        .find_one(doc! { "project_id": project_id, "keys": &input.name_key })
        .await?;

    // A Concept found by the name may own it only as an Alias: that is a different Concept.
    if let Some(owner) = &existing
        && owner.keys[0] != input.name_key
    {
        return Err(alias_taken(&input.name_key, owner).into());
    }

    let new: Vec<&(String, String)> = input
        .aliases
        .iter()
        .filter(|(_, key)| existing.as_ref().is_none_or(|c| !c.keys.contains(key)))
        .collect();
    if let Some(existing) = &existing
        && new.is_empty()
    {
        return Ok(MergeOutcome::Unchanged(existing.clone()));
    }

    let mut wanted: Vec<&str> = new.iter().map(|(_, key)| key.as_str()).collect();
    if existing.is_none() {
        wanted.insert(0, &input.name_key);
    }
    let mut owner_filter = doc! { "project_id": project_id, "keys": { "$in": &wanted } };
    if let Some(existing) = &existing {
        owner_filter.insert("_id", doc! { "$ne": existing.id });
    }
    if let Some(owner) = concepts.find_one(owner_filter).await? {
        let key = wanted
            .iter()
            .find(|key| owner.keys.iter().any(|k| k == *key))
            .copied()
            .unwrap_or_default();
        return Err(alias_taken(key, &owner).into());
    }

    let now = bson::DateTime::now();
    match existing {
        None => {
            let concept = ConceptDoc {
                id: ObjectId::new(),
                project_id,
                concept: input.name.clone(),
                aliases: new.iter().map(|(display, _)| display.clone()).collect(),
                keys: wanted.iter().map(|key| (*key).to_owned()).collect(),
                created_by: email.to_owned(),
                updated_by: email.to_owned(),
                created_at: now,
                updated_at: now,
            };
            concepts.insert_one(&concept).await?;
            Ok(MergeOutcome::Created(concept))
        }
        Some(mut concept) => {
            if concept.aliases.len() + new.len() > MAX_ALIASES {
                return Err(ApiError::TooManyAliases.into());
            }
            let displays: Vec<&str> = new.iter().map(|(display, _)| display.as_str()).collect();
            // Matching the keys we read guards against a concurrent merge into this Concept.
            let result = concepts
                .update_one(
                    doc! { "_id": concept.id, "keys": { "$size": concept.keys.len() as i64 } },
                    doc! {
                        "$push": {
                            "aliases": { "$each": &displays },
                            "keys": { "$each": &wanted },
                        },
                        "$set": { "updated_by": email, "updated_at": now },
                    },
                )
                .await?;
            if result.matched_count == 0 {
                return Err(MergeError::Raced);
            }
            concept
                .aliases
                .extend(displays.iter().map(|d| (*d).to_owned()));
            concept.keys.extend(wanted.iter().map(|k| (*k).to_owned()));
            concept.updated_by = email.to_owned();
            concept.updated_at = now;
            Ok(MergeOutcome::Merged(concept))
        }
    }
}

fn alias_taken(key: &str, owner: &ConceptDoc) -> ApiError {
    ApiError::AliasTaken {
        key: key.to_owned(),
        concept: owner.concept.clone(),
    }
}
