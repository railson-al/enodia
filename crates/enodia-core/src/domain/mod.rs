mod host;
mod identity;
mod known_host;
mod snippet;
mod workspace;

pub use host::{
    Environment, Group, Host, HostDraft, SessionMode, normalize_tags, validate_address,
};
pub use identity::{Credential, Identity, IdentityKind, IdentitySummary};
pub use known_host::KnownHost;
pub use snippet::Snippet;
pub use workspace::{Pane, PaneSource, SplitDirection, WorkspaceLayout, WorkspaceTab};

use serde::{Deserialize, Serialize};

/// Kinds of record kept in the encrypted library and replicated by sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Host,
    Group,
    Identity,
    KnownHost,
    Snippet,
    Workspace,
}

impl RecordKind {
    pub const ALL: [Self; 6] = [
        Self::Host,
        Self::Group,
        Self::Identity,
        Self::KnownHost,
        Self::Snippet,
        Self::Workspace,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Group => "group",
            Self::Identity => "identity",
            Self::KnownHost => "known_host",
            Self::Snippet => "snippet",
            Self::Workspace => "workspace",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// Credentials and fingerprints: concurrent edits always need review.
    pub const fn is_security_sensitive(self) -> bool {
        matches!(self, Self::Identity | Self::KnownHost)
    }
}
