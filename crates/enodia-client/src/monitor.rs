use std::{
    sync::{Arc, PoisonError},
    time::{Duration, Instant},
};

use enodia_core::{Error, ErrorCode, Result};
use enodia_monitor::{COMMAND, CpuTimes, Metrics, OUTPUT_LIMIT};
use serde::Serialize;
use uuid::Uuid;

use crate::{Client, sync::now};

const TIMEOUT: Duration = Duration::from_secs(10);
/// Asking more often returns the previous reading.
const BUDGET: Duration = Duration::from_millis(900);
/// An older reading would turn the current usage into an average of hours.
const INTERVAL: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Serialize)]
pub struct HostMetrics {
    /// Seconds since the Unix epoch, by the clock of this computer.
    pub taken_at: u64,
    /// Round trip of an SSH request, in milliseconds.
    pub ssh_rtt_ms: Option<f64>,
    #[serde(flatten)]
    pub metrics: Metrics,
}

#[derive(Default)]
pub(crate) struct Monitor(tokio::sync::Mutex<Option<Reading>>);

struct Reading {
    at: Instant,
    times: Option<CpuTimes>,
    shown: HostMetrics,
}

impl Client {
    /// Reads the metrics of a host once, on its own channel of a connection
    /// that is already open. Never connects, so it never asks for anything.
    pub async fn host_metrics(&self, host_id: Uuid) -> Result<HostMetrics> {
        let connection = self.live_connection(host_id).await?.ok_or_else(|| {
            Error::new(
                ErrorCode::Disconnected,
                "Open a session on this host to see its metrics.",
            )
        })?;
        let monitor: Arc<Monitor> = self
            .inner
            .monitors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(host_id)
            .or_default()
            .clone();
        // One reading at a time: a slow host is not asked again meanwhile.
        let mut last = monitor.0.lock().await;
        if let Some(reading) = last.as_ref().filter(|r| r.at.elapsed() < BUDGET) {
            return Ok(reading.shown.clone());
        }
        let rtt = connection.round_trip(TIMEOUT).await?;
        let output = connection.exec(COMMAND, OUTPUT_LIMIT, TIMEOUT).await?;
        let at = Instant::now();
        let earlier = last
            .as_ref()
            .filter(|r| r.at.elapsed() < INTERVAL)
            .and_then(|r| r.times);
        let (metrics, times) = enodia_monitor::parse(&output.stdout, earlier)?;
        let shown = HostMetrics {
            taken_at: now(),
            ssh_rtt_ms: Some(rtt.as_secs_f64() * 1000.0),
            metrics,
        };
        *last = Some(Reading {
            at,
            times,
            shown: shown.clone(),
        });
        Ok(shown)
    }
}
