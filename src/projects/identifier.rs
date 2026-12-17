//! Project Identifier normalization: any git remote URL form becomes `host/owner/repo`.

use crate::error::ApiError;

/// Normalizes a git remote URL (SSH, scp-style, HTTPS, with or without `.git`,
/// trailing slash, credentials, or port) to a lowercase `host/owner/repo`.
pub fn normalize(remote_url: &str) -> Result<String, ApiError> {
    let invalid = || ApiError::InvalidRemoteUrl(remote_url.to_owned());

    let trimmed = remote_url.trim();
    let (host, path) = match trimmed.split_once("://") {
        Some((_scheme, rest)) => {
            let (authority, path) = rest.split_once('/').ok_or_else(invalid)?;
            (strip_port(strip_userinfo(authority)), path)
        }
        None => {
            // scp-like syntax: [user@]host:owner/repo
            let (authority, path) = trimmed.split_once(':').ok_or_else(invalid)?;
            (strip_userinfo(authority), path)
        }
    };

    let path = path.trim_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_end_matches('/');

    let segments: Vec<&str> = path.split('/').collect();
    if host.is_empty() || segments.len() < 2 || segments.iter().any(|s| s.is_empty()) {
        return Err(invalid());
    }
    Ok(format!("{host}/{path}").to_lowercase())
}

fn strip_userinfo(authority: &str) -> &str {
    authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
}

fn strip_port(host: &str) -> &str {
    host.split_once(':').map_or(host, |(name, _)| name)
}
