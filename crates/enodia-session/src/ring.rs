use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use tokio::sync::Notify;

const MAX_FRAME: usize = 64 * 1024;

#[derive(Default)]
struct Inner {
    data: VecDeque<u8>,
    /// Absolute offset just past the newest byte.
    end: u64,
    /// Acknowledged offset of each view that applies backpressure.
    paced: BTreeMap<u64, u64>,
    next_view: u64,
    closed: bool,
}

/// Bounded output history addressed by absolute byte offsets.
pub(crate) struct Ring {
    capacity: usize,
    inner: Mutex<Inner>,
    /// New output or end of stream.
    grown: Notify,
    /// A view caught up or left.
    acked: Notify,
}

/// Output starting at `cursor`. `gap` means older bytes were lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub cursor: u64,
    pub gap: bool,
    pub data: Vec<u8>,
}

impl Ring {
    pub fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            capacity: capacity.max(MAX_FRAME),
            inner: Mutex::default(),
            grown: Notify::new(),
            acked: Notify::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // No code panics while holding the lock, so the data is consistent.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, bytes: &[u8]) {
        let mut inner = self.lock();
        inner.end += bytes.len() as u64;
        let bytes = &bytes[bytes.len().saturating_sub(self.capacity)..];
        let excess = (inner.data.len() + bytes.len()).saturating_sub(self.capacity);
        inner.data.drain(..excess);
        inner.data.extend(bytes);
        drop(inner);
        self.grown.notify_waiters();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.grown.notify_waiters();
        self.acked.notify_waiters();
    }

    /// Resolves once every paced view is within half the buffer.
    pub async fn writable(&self) {
        loop {
            let acked = self.acked.notified();
            tokio::pin!(acked);
            acked.as_mut().enable();
            {
                let inner = self.lock();
                let limit = inner.end.saturating_sub(self.capacity as u64 / 2);
                if inner.closed || inner.paced.values().all(|&seen| seen >= limit) {
                    return;
                }
            }
            acked.await;
        }
    }

    /// `from: None` replays everything still buffered.
    pub fn subscribe(self: &Arc<Self>, from: Option<u64>, paced: bool) -> Subscription {
        let mut inner = self.lock();
        let oldest = inner.end - inner.data.len() as u64;
        let cursor = from.unwrap_or(oldest).min(inner.end);
        let view = inner.next_view;
        inner.next_view += 1;
        if paced {
            inner.paced.insert(view, cursor.max(oldest));
        }
        drop(inner);
        Subscription {
            ring: self.clone(),
            view,
            cursor,
        }
    }

    pub fn ack(&self, view: u64, cursor: u64) {
        let mut inner = self.lock();
        let end = inner.end;
        if let Some(seen) = inner.paced.get_mut(&view) {
            *seen = (*seen).max(cursor.min(end));
        }
        drop(inner);
        self.acked.notify_waiters();
    }
}

/// One view of the output. Dropping it releases its backpressure.
pub struct Subscription {
    ring: Arc<Ring>,
    view: u64,
    cursor: u64,
}

impl Subscription {
    /// Identifies this view in [`crate::Session::ack`].
    pub const fn view(&self) -> u64 {
        self.view
    }

    /// Next frame, or `None` after the session ended and was fully read.
    pub async fn next(&mut self) -> Option<Frame> {
        loop {
            let grown = self.ring.grown.notified();
            tokio::pin!(grown);
            grown.as_mut().enable();
            {
                let inner = self.ring.lock();
                let oldest = inner.end - inner.data.len() as u64;
                if self.cursor < inner.end {
                    let gap = self.cursor < oldest;
                    let start = self.cursor.max(oldest);
                    let skip = usize::try_from(start - oldest).unwrap_or(0);
                    let data: Vec<u8> = inner.data.range(skip..).take(MAX_FRAME).copied().collect();
                    self.cursor = start + data.len() as u64;
                    return Some(Frame {
                        cursor: start,
                        gap,
                        data,
                    });
                }
                if inner.closed {
                    return None;
                }
            }
            grown.await;
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.ring.lock().paced.remove(&self.view);
        self.ring.acked.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn replays_from_a_cursor_and_reports_gaps() {
        let ring = Ring::new(MAX_FRAME);
        ring.push(b"hello ");
        ring.push(b"world");
        let mut late = ring.subscribe(Some(6), false);
        assert_eq!(
            late.next().await,
            Some(Frame {
                cursor: 6,
                gap: false,
                data: b"world".to_vec()
            })
        );
        ring.push(&vec![b'x'; MAX_FRAME]);
        let mut old = ring.subscribe(Some(0), false);
        let frame = old.next().await.unwrap();
        assert!(frame.gap);
        assert_eq!(frame.cursor, 11);
        ring.close();
        assert_eq!(old.next().await, None);
    }

    #[tokio::test]
    async fn paced_views_hold_the_writer_until_they_ack_or_leave() {
        let ring = Ring::new(MAX_FRAME);
        let view = ring.subscribe(None, true);
        ring.push(&vec![0; MAX_FRAME / 2]);
        ring.writable().await;
        ring.push(b"!");
        let blocked = tokio::time::timeout(Duration::from_millis(50), ring.writable()).await;
        assert!(blocked.is_err());
        ring.ack(view.view(), 1);
        ring.writable().await;
        ring.push(b"!");
        drop(view);
        ring.writable().await;
    }
}
