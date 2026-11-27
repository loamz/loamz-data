//! Workspaces: where people work. Pure.

pub const ENTITLEMENTS: [&str; 3] = ["sql-access", "compute-create", "sandbox-access"];

/// What a person is in a workspace, as one predefined bundle of the places they may use. What they may do to data inside those places is still
/// the grants' (Unity Catalog privileges), and what a person may start at all is still the entitlements: roles never widen either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Sees dashboards and nothing else (clients, a chatbot's service principal). Read-only.
    Viewer,
    /// Viewer, plus the data catalog, SQL and saved queries, and makes dashboards.
    Analyst,
    /// Everything except administering the workspace: jobs, pipelines, compute, models, the AI gateway.
    User,
    /// Everything, and the workspace's people, settings and keys.
    Admin,
}

impl Role {
    pub const ALL: [Self; 4] = [Self::Viewer, Self::Analyst, Self::User, Self::Admin];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Analyst => "analyst",
            Self::User => "user",
            Self::Admin => "admin",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }

    /// Higher holds more.
    #[must_use]
    pub fn rank(self) -> u8 {
        match self {
            Self::Viewer => 0,
            Self::Analyst => 1,
            Self::User => 2,
            Self::Admin => 3,
        }
    }

    /// Whether the role may use a route of the workspace: `rest` is what follows `/api/v1/workspaces/{ws}` ("" for the workspace itself). Anything
    /// not named here is refused (a new route is closed to viewers and analysts until it is listed).
    #[must_use]
    pub fn allows(self, rest: &str, read: bool) -> bool {
        let area = rest.trim_start_matches('/').split('/').next().unwrap_or("");
        match self {
            Self::User | Self::Admin => true,
            Self::Viewer => (area.is_empty() && read) || area == "superset-ui",
            Self::Analyst => {
                matches!(area, "sql" | "queries" | "superset-ui")
                    || (read
                        && matches!(
                            area,
                            "" | "catalogs"
                                | "securables"
                                | "tables"
                                | "volumes"
                                | "functions"
                                | "search"
                                | "runs"
                                | "iceberg"
                        ))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
    pub org_id: String,
    pub name: String,
    pub created_ms: i64,
}

/// A service principal: an identity of one workspace that is not a person (a BI tool, an ML app, a pipeline). It signs in with a
/// token we issue and is named in grants and assignments as `sp:<id>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServicePrincipal {
    pub id: String,
    pub org_id: String,
    pub workspace_id: String,
    pub name: String,
    pub created_by: String,
    pub created_ms: i64,
}

impl ServicePrincipal {
    /// How grants, assignments and the audit trail name it.
    #[must_use]
    pub fn principal(&self) -> String {
        format!("sp:{}", self.id)
    }
}

/// What a service principal's token starts with, so a request can tell it from a person's.
pub const TOKEN_PREFIX: &str = "lsp_";

/// What an editor token starts with (`et_…`): a person's code editor speaking for them in one workspace.
pub const EDITOR_TOKEN_PREFIX: &str = "et_";

/// One person's open code editor in one workspace. Only hashes of the cookie and the token are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorSession {
    pub id_hash: String,
    pub org_id: String,
    pub workspace_id: String,
    pub person: String,
    /// The person as they were when the session was opened (name, email, groups), as JSON.
    pub identity: String,
    pub created_ms: i64,
    pub expires_ms: i64,
    pub last_seen_ms: i64,
}

/// The workspace a site address belongs to: a workspace is its own site, `w-<id>.<base>` (a port may follow). The first of several
/// forwarded hosts is the one the browser used.
#[must_use]
pub fn workspace_of_host(host: &str) -> Option<String> {
    workspace_of_prefixed_host(host, "w-")
}

/// The workspace `MLflow`'s own address belongs to: `m-<id>.<base>`, a sibling of the workspace's site, so that what `MLflow` serves is
/// another origin than the console.
#[must_use]
pub fn workspace_of_mlflow_host(host: &str) -> Option<String> {
    workspace_of_prefixed_host(host, "m-")
}

/// The workspace Airflow's own address belongs to: `a-<id>.<base>`, another sibling of the workspace's site (proposal 0014).
#[must_use]
pub fn workspace_of_airflow_host(host: &str) -> Option<String> {
    workspace_of_prefixed_host(host, "a-")
}

/// The workspace Superset's own address belongs to: `s-<id>.<base>` (proposal 0019).
#[must_use]
pub fn workspace_of_superset_host(host: &str) -> Option<String> {
    workspace_of_prefixed_host(host, "s-")
}

/// The workspace of any framed tool's own address (`m-` for `MLflow`, `a-` for Airflow, `s-` for Superset): all sit on one kind of session.
#[must_use]
pub fn workspace_of_tool_host(host: &str) -> Option<String> {
    workspace_of_mlflow_host(host)
        .or_else(|| workspace_of_airflow_host(host))
        .or_else(|| workspace_of_superset_host(host))
}

fn workspace_of_prefixed_host(host: &str, prefix: &str) -> Option<String> {
    let first = host.split(',').next()?.trim();
    let name = first.split(':').next()?;
    let label = name.split('.').next()?.to_ascii_lowercase();
    let id = label.strip_prefix(prefix)?.to_owned();
    (!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .then_some(id)
}

/// An editor token's row joined with its session: when the token ends, and who it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorTokenRow {
    pub org_id: String,
    pub workspace_id: String,
    pub identity: String,
    pub token_expires_ms: i64,
    pub session_expires_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub principal: String,
    pub role: Role,
}

/// A workspace name is what people pick it by: words, digits, spaces, dashes, up to 64 characters.
#[must_use]
pub fn valid_name(n: &str) -> bool {
    let t = n.trim();
    !t.is_empty()
        && t == n
        && n.chars().count() <= 64
        && n.chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_')
}

/// The most a principal holds in a workspace is the highest role among the principals they speak as (themselves and their groups).
#[must_use]
pub fn best_role(members: &[Member], principals: &[String]) -> Option<Role> {
    members
        .iter()
        .filter(|m| principals.contains(&m.principal))
        .map(|m| m.role)
        .fold(None, |best: Option<Role>, r| {
            Some(best.map_or(r, |b| if r.rank() > b.rank() { r } else { b }))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_address_names_its_workspace() {
        assert_eq!(
            workspace_of_host("w-1EC9.data.loamz.com").as_deref(),
            Some("1ec9")
        );
        assert_eq!(
            workspace_of_host("w-ab-12.localhost:5180, proxy.internal").as_deref(),
            Some("ab-12")
        );
        assert_eq!(workspace_of_host("data.loamz.com"), None);
        assert_eq!(workspace_of_host("w-.data.loamz.com"), None);
        assert_eq!(workspace_of_host("w-zz.data.loamz.com"), None);
        assert_eq!(workspace_of_host(""), None);
    }

    #[test]
    fn a_service_principal_is_named_sp_and_its_id() {
        let sp = ServicePrincipal {
            id: "abc".into(),
            org_id: "o".into(),
            workspace_id: "w".into(),
            name: "bi".into(),
            created_by: "user:ana".into(),
            created_ms: 1,
        };
        assert_eq!(sp.principal(), "sp:abc");
    }

    #[test]
    fn names_are_plain() {
        assert!(valid_name("Finance"));
        assert!(valid_name("team-a_2026 east"));
        for bad in ["", " lead", "trail ", "a/b", "<b>", &"x".repeat(65)] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_best_role_among_a_person_and_their_groups_wins() {
        let members = vec![
            Member {
                principal: "group:/eng".into(),
                role: Role::Admin,
            },
            Member {
                principal: "user:cy".into(),
                role: Role::User,
            },
        ];
        assert_eq!(
            best_role(&members, &["user:cy".into(), "group:/eng".into()]),
            Some(Role::Admin)
        );
        assert_eq!(best_role(&members, &["user:cy".into()]), Some(Role::User));
        assert_eq!(best_role(&members, &["user:zed".into()]), None);
    }

    #[test]
    fn a_role_opens_its_places_and_no_others() {
        assert!(Role::Viewer.allows("/superset-ui/session", false));
        assert!(Role::Viewer.allows("", true));
        assert!(!Role::Viewer.allows("", false));
        assert!(!Role::Viewer.allows("/sql/statements", false));
        assert!(!Role::Viewer.allows("/securables", true));
        assert!(Role::Analyst.allows("/sql/statements", false));
        assert!(Role::Analyst.allows("/securables", true));
        assert!(!Role::Analyst.allows("/securables", false));
        assert!(!Role::Analyst.allows("/gateway/endpoints", true));
        assert!(!Role::Analyst.allows("/some-new-route", true));
        assert!(Role::User.allows("/gateway/endpoints", false));
        assert!(
            Role::ALL
                .iter()
                .all(|r| Role::parse(r.as_str()) == Some(*r))
        );
    }

    #[test]
    fn the_highest_role_of_a_person_and_their_groups_holds() {
        let m = |p: &str, role| Member {
            principal: p.into(),
            role,
        };
        let members = [
            m("user:a", Role::Viewer),
            m("group:g", Role::Analyst),
            m("group:h", Role::User),
        ];
        assert_eq!(best_role(&members, &["user:a".into()]), Some(Role::Viewer));
        assert_eq!(
            best_role(&members, &["user:a".into(), "group:g".into()]),
            Some(Role::Analyst)
        );
        assert_eq!(
            best_role(&members, &["group:g".into(), "group:h".into()]),
            Some(Role::User)
        );
        assert_eq!(best_role(&members, &["user:z".into()]), None);
    }
}
