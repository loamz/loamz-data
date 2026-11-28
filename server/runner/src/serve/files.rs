//! The model's files: listed and downloaded from the Data server with this agent's own secret, into a folder made for one run.
//!
//! A model's files are untrusted. Every path is checked here again (the server's answer is not taken on trust), sizes are held to
//! what the listing promised, and nothing but plain files is ever created, so the folder holds no link that could point elsewhere.
//! It is mounted read-only into the sandbox.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use tokio::io::AsyncWriteExt;

/// The most files, the most one file may weigh, and the most all of them may weigh.
pub const MAX_FILES: usize = 500;
pub const MAX_FILE: u64 = 1 << 30;
pub const MAX_TOTAL: u64 = 2 << 30;
const MAX_PATH: usize = 512;
const MAX_PART: usize = 255;
/// The listing is a few lines per file; anything bigger is not a listing.
const MAX_LISTING: usize = 1 << 20;

#[derive(Debug, Deserialize)]
struct Listing {
    files: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    path: String,
    size: u64,
}

/// A path from the server, as a plain relative one: every part is a name (not empty, not `.` or `..`), no leading `/`, no `\`, no
/// control characters.
///
/// # Errors
/// What is wrong with it.
pub fn plain_relative(path: &str) -> Result<PathBuf, String> {
    let unsafe_path = || format!("the server sent an unsafe model file path {path:?}");
    if path.is_empty()
        || path.len() > MAX_PATH
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return Err(unsafe_path());
    }
    let mut out = PathBuf::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.len() > MAX_PART {
            return Err(unsafe_path());
        }
        out.push(part);
    }
    Ok(out)
}

/// Checks a whole listing before anything is downloaded: plain paths, no repeats, sizes inside the limits.
fn check(listing: &Listing) -> Result<(), String> {
    if listing.files.is_empty() {
        return Err("the model has no files".into());
    }
    if listing.files.len() > MAX_FILES {
        return Err(format!("the model has more than {MAX_FILES} files"));
    }
    let mut total = 0_u64;
    let mut seen = std::collections::BTreeSet::new();
    for entry in &listing.files {
        plain_relative(&entry.path)?;
        if !seen.insert(entry.path.as_str()) {
            return Err(format!("the model lists {:?} twice", entry.path));
        }
        if entry.size > MAX_FILE {
            return Err(format!(
                "{:?} is larger than a model file may be",
                entry.path
            ));
        }
        total = total
            .checked_add(entry.size)
            .filter(|t| *t <= MAX_TOTAL)
            .ok_or("the model is larger than this machine will take")?;
    }
    Ok(())
}

/// The Data server's two routes for a serve run's model files.
pub struct Files {
    pub http: reqwest::Client,
    pub base: String,
    pub run: String,
    pub secret: String,
}

impl Files {
    fn url(&self, path: Option<&str>) -> Result<reqwest::Url, String> {
        let mut url = reqwest::Url::parse(&format!(
            "{}/api/v1/agent/serve/{}/files",
            self.base.trim_end_matches('/'),
            self.run
        ))
        .map_err(|e| format!("the Data address is not valid: {e}"))?;
        if let Some(path) = path {
            url.path_segments_mut()
                .map_err(|()| "the Data address cannot be a base".to_owned())?
                .extend(path.split('/'));
        }
        Ok(url)
    }

    async fn listing(&self) -> Result<Listing, String> {
        let mut answer = self
            .http
            .get(self.url(None)?)
            .bearer_auth(&self.secret)
            .send()
            .await
            .map_err(|e| format!("listing the model's files: {e}"))?;
        if !answer.status().is_success() {
            return Err(format!(
                "listing the model's files: the server answered {}",
                answer.status()
            ));
        }
        let mut body = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(|e| e.to_string())? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_LISTING {
                return Err("the list of the model's files is too long".into());
            }
        }
        let listing: Listing = serde_json::from_slice(&body)
            .map_err(|_| "the list of the model's files is not readable".to_owned())?;
        check(&listing)?;
        Ok(listing)
    }

    async fn download(&self, entry: &Entry, to: &Path) -> Result<(), String> {
        let mut answer = self
            .http
            .get(self.url(Some(&entry.path))?)
            .bearer_auth(&self.secret)
            .send()
            .await
            .map_err(|e| format!("reading {}: {e}", entry.path))?;
        if !answer.status().is_success() {
            return Err(format!(
                "reading {}: the server answered {}",
                entry.path,
                answer.status()
            ));
        }
        if let Some(parent) = to.parent() {
            tokio::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o755)
                .create(parent)
                .await
                .map_err(|e| e.to_string())?;
        }
        // `create_new` never follows a link and never replaces a file: the folder was empty, so only a repeated path could collide.
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o444)
            .open(to)
            .await
            .map_err(|e| format!("{}: {e}", entry.path))?;
        let mut written = 0_u64;
        while let Some(chunk) = answer.chunk().await.map_err(|e| e.to_string())? {
            written += chunk.len() as u64;
            if written > entry.size {
                return Err(format!("{} is larger than the server said", entry.path));
            }
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        }
        file.flush().await.map_err(|e| e.to_string())?;
        if written != entry.size {
            return Err(format!("{} is smaller than the server said", entry.path));
        }
        Ok(())
    }

    /// Downloads every file of the model into `folder` (which must be empty or not exist) and returns how many.
    ///
    /// # Errors
    /// The server could not be reached or refused, a path or size is not acceptable, or a file could not be written.
    pub async fn fetch(&self, folder: &Path) -> Result<usize, String> {
        let listing = self.listing().await?;
        tokio::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(folder)
            .await
            .map_err(|e| e.to_string())?;
        for entry in &listing.files {
            self.download(entry, &folder.join(plain_relative(&entry.path)?))
                .await?;
        }
        Ok(listing.files.len())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_relative_paths_are_taken() {
        assert_eq!(plain_relative("model.pkl").unwrap(), Path::new("model.pkl"));
        assert_eq!(
            plain_relative("a/b c/d.json").unwrap(),
            Path::new("a/b c/d.json")
        );
        for bad in [
            "",
            "/etc/passwd",
            "..",
            "../x",
            "a/../x",
            "a/./b",
            "a//b",
            "a/",
            ".",
            "a\\b",
            "a\0b",
            "a\nb",
        ] {
            assert!(plain_relative(bad).is_err(), "{bad:?}");
        }
        assert!(plain_relative(&"a/".repeat(300)).is_err());
        assert!(plain_relative(&"a".repeat(256)).is_err());
    }

    fn listing(files: &[(&str, u64)]) -> Listing {
        Listing {
            files: files
                .iter()
                .map(|(path, size)| Entry {
                    path: (*path).to_owned(),
                    size: *size,
                })
                .collect(),
        }
    }

    #[test]
    fn a_listing_is_checked_before_anything_is_downloaded() {
        assert!(check(&listing(&[("MLmodel", 10), ("model.pkl", 100)])).is_ok());
        assert!(check(&listing(&[])).is_err());
        assert!(check(&listing(&[("a", 1), ("a", 1)])).is_err());
        assert!(check(&listing(&[("../a", 1)])).is_err());
        assert!(check(&listing(&[("a", MAX_FILE + 1)])).is_err());
        assert!(check(&listing(&[("a", MAX_FILE), ("b", MAX_FILE), ("c", 1)])).is_err());
        let many: Vec<(String, u64)> = (0..=MAX_FILES).map(|i| (format!("f{i}"), 1)).collect();
        let many: Vec<(&str, u64)> = many.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        assert!(check(&listing(&many)).is_err());
    }

    #[test]
    fn urls_encode_each_part_of_a_path() {
        let files = Files {
            http: reqwest::Client::new(),
            base: "http://h:1/".into(),
            run: "r1".into(),
            secret: String::new(),
        };
        assert_eq!(
            files.url(None).unwrap().as_str(),
            "http://h:1/api/v1/agent/serve/r1/files"
        );
        assert_eq!(
            files.url(Some("a b/c#d.pkl")).unwrap().as_str(),
            "http://h:1/api/v1/agent/serve/r1/files/a%20b/c%23d.pkl"
        );
    }
}
