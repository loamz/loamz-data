//! Pure rules for the places code lives (proposal 0010): the reserved catalog's layout, and how a path in the `WebDAV` address is read.

use sha2::{Digest, Sha256};

/// The schema of the reserved catalog that holds the volumes.
pub const FILES: &str = "files";
/// The volume everyone in the workspace shares.
pub const SHARED: &str = "shared";
/// Who owns the reserved catalog, its schema and the shared volume: nobody a person could be.
pub const SYSTEM_OWNER: &str = "sp:loamz";

/// The name of a person's own volume: `home_` and a short form of their id, with a few characters of its hash so two ids that read
/// alike never share one.
#[must_use]
pub fn home_name(subject: &str) -> String {
    let mut slug = String::new();
    for c in subject.chars() {
        let c = c.to_ascii_lowercase();
        let c = if c.is_ascii_alphanumeric() { c } else { '_' };
        if !(c == '_' && slug.ends_with('_')) {
            slug.push(c);
        }
        if slug.len() == 16 {
            break;
        }
    }
    let slug = slug.trim_matches('_');
    let digest = Sha256::digest(subject.as_bytes());
    let tail = format!("{:02x}{:02x}{:02x}", digest[0], digest[1], digest[2]);
    if slug.is_empty() {
        format!("home_{tail}")
    } else {
        format!("home_{slug}_{tail}")
    }
}

/// What the first segment of a `WebDAV` path names.
#[derive(Debug, PartialEq, Eq)]
pub enum Volume {
    /// `shared`: the workspace's shared volume.
    Shared,
    /// `home`: the caller's own volume.
    Home,
    /// `catalog.schema.volume`: any volume the caller may read.
    Named([String; 3]),
}

/// A `WebDAV` path read: the volume it starts with and the path inside it (no slashes at the ends, never `..`).
#[derive(Debug, PartialEq, Eq)]
pub struct DavPath {
    pub volume: Option<Volume>,
    pub inside: String,
}

/// Reads the part of the address after `/dav/`. `None` if it is not an honest path: an empty or `.` or `..` segment inside it, a backslash
/// or a control character.
#[must_use]
pub fn read_path(raw: &str) -> Option<DavPath> {
    let trimmed = raw.trim_matches('/');
    if trimmed.is_empty() {
        return Some(DavPath {
            volume: None,
            inside: String::new(),
        });
    }
    let mut parts = Vec::new();
    for p in trimmed.split('/') {
        if p.is_empty()
            || p == "."
            || p == ".."
            || p.contains(['\\', '\0'])
            || p.chars().any(char::is_control)
        {
            return None;
        }
        parts.push(p);
    }
    let first = parts[0];
    let volume = match first {
        "shared" => Volume::Shared,
        "home" => Volume::Home,
        other => {
            let names: Vec<&str> = other.split('.').collect();
            let [a, b, c] = names.as_slice() else {
                return None;
            };
            if ![a, b, c]
                .iter()
                .all(|n| crate::governance::catalogs::model::valid_name(n))
            {
                return None;
            }
            Volume::Named([(*a).to_owned(), (*b).to_owned(), (*c).to_owned()])
        }
    };
    Some(DavPath {
        volume: Some(volume),
        inside: parts[1..].join("/"),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_home_name_is_a_valid_volume_name_and_differs_per_person() {
        let a = home_name("2ab95836-03b7-4c9b-85ed-c684796f7cbc");
        let b = home_name("2ab95836-03b7-4c9b-85ed-c684796f7cbd");
        assert!(crate::governance::catalogs::model::valid_name(&a), "{a}");
        assert!(a.len() <= 63);
        assert_ne!(a, b);
        assert_eq!(a, home_name("2ab95836-03b7-4c9b-85ed-c684796f7cbc"));
        assert!(crate::governance::catalogs::model::valid_name(&home_name(
            "kc-ana@acme.test"
        )));
        assert!(crate::governance::catalogs::model::valid_name(&home_name(
            "--"
        )));
    }

    #[test]
    fn paths_are_read_strictly() {
        assert_eq!(read_path("").unwrap().volume, None);
        assert_eq!(read_path("/").unwrap().inside, "");
        let p = read_path("shared/common/clean.py").unwrap();
        assert_eq!(p.volume, Some(Volume::Shared));
        assert_eq!(p.inside, "common/clean.py");
        assert_eq!(read_path("home/").unwrap().volume, Some(Volume::Home));
        assert_eq!(
            read_path("nyc.main.uploads/a").unwrap().volume,
            Some(Volume::Named([
                "nyc".into(),
                "main".into(),
                "uploads".into()
            ]))
        );
        assert!(read_path("shared/../x").is_none());
        assert!(read_path("shared/./x").is_none());
        assert!(read_path("shared//x").is_none());
        assert!(read_path("shared/a\\b").is_none());
        assert!(read_path("nyc.main/a").is_none());
        assert!(read_path("Nyc.main.x/a").is_none());
        assert!(read_path("elsewhere").is_none());
    }
}
