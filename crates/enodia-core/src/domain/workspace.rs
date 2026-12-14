use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Persisted layout. Panes describe what to open, never a live connection:
/// a restored pane always starts disconnected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLayout {
    pub id: Uuid,
    pub name: String,
    pub tabs: Vec<WorkspaceTab>,
    pub active_tab: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceTab {
    pub title: String,
    pub root: Pane,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Pane {
    Leaf {
        source: PaneSource,
    },
    Split {
        direction: SplitDirection,
        /// Share of the first child, 0.05–0.95.
        ratio: f64,
        first: Box<Pane>,
        second: Box<Pane>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PaneSource {
    Local,
    Host {
        host_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tmux: Option<String>,
        /// Session on the user's server.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        managed: Option<Uuid>,
    },
}
