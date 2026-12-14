use async_trait::async_trait;
use enodia_core::{Error, Result};
use enodia_protocol::{Envelope, api::Page};
use enodia_storage::RemoteCursor;

use crate::{IngestReport, SyncEngine};

/// Something that stores or relays envelopes: the server or another device.
#[async_trait]
pub trait Remote: Send + Sync {
    async fn pull(&self, cursor: u64) -> Result<Page>;
    /// All or nothing. Repeating a delivered batch has no effect.
    async fn push(&self, envelopes: Vec<Envelope>) -> Result<()>;
}

#[derive(Debug, Clone, Default)]
pub struct SyncReport {
    pub received: IngestReport,
    pub sent: usize,
    /// The remote lost or replaced its log, for example after restoring a
    /// backup. Everything was compared and sent again.
    pub rewound: bool,
}

/// Exchanges everything both sides miss. Safe to interrupt at any point: the
/// cursors only move together with what they account for.
pub async fn sync(engine: &SyncEngine, name: &str, remote: &dyn Remote) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    let mut cursor = engine.store().remote(name).await?;
    loop {
        let page = remote.pull(cursor.pull).await?;
        if cursor.log_id != Some(page.log_id) || page.head < cursor.pull {
            if report.rewound {
                return Err(Error::storage(
                    "The remote log keeps changing. Try again later.",
                ));
            }
            report.rewound = cursor.log_id.is_some();
            let restart = cursor.pull > 0;
            cursor = RemoteCursor {
                log_id: Some(page.log_id),
                pull: 0,
                push: 0,
            };
            let mut tx = engine.store().sync_tx().await?;
            tx.clear_origin(name).await?;
            tx.set_remote(name, &cursor).await?;
            tx.commit().await?;
            if restart {
                continue;
            }
        }
        if page.next < cursor.pull || (page.next == cursor.pull && page.head > page.next) {
            return Err(Error::storage("The remote sent an invalid page."));
        }
        cursor.pull = page.next;
        let received = engine.ingest(name, page.envelopes, Some(&cursor)).await?;
        report.received.add(&received);
        if cursor.pull >= page.head {
            break;
        }
    }
    loop {
        let (envelopes, next, head) = engine.outgoing(cursor.push, Some(name)).await?;
        if !envelopes.is_empty() {
            report.sent += envelopes.len();
            remote.push(envelopes).await?;
        }
        if next != cursor.push {
            cursor.push = next;
            let mut tx = engine.store().sync_tx().await?;
            tx.set_remote(name, &cursor).await?;
            tx.commit().await?;
        }
        if next >= head {
            return Ok(report);
        }
    }
}
