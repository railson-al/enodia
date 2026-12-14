//! Metrics of Linux hosts, read with one fixed command and no agent.
//!
//! The command takes nothing from the user or the host. What the host prints
//! is untrusted: whatever cannot be read is absent, never zero.

use enodia_core::{Error, ErrorCode, Result};
use serde::Serialize;

/// Runs in any login shell. `df` skips network file systems where it can,
/// because an unreachable one would block it.
pub const COMMAND: &str = "exec sh -c 'LC_ALL=C; export LC_ALL; \
    echo @os; uname -s; \
    echo @stat; head -n 1 /proc/stat; \
    echo @memory; head -n 60 /proc/meminfo; \
    echo @load; cat /proc/loadavg; \
    echo @uptime; cat /proc/uptime; \
    echo @disk; df -Pkl || df -Pk /' 2>/dev/null";
/// More than any real host prints.
pub const OUTPUT_LIMIT: usize = 64 * 1024;
const DISKS: usize = 16;
const MOUNT: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Metrics {
    /// Busy share since the previous reading, which the first one lacks.
    pub cpu_percent: Option<f64>,
    pub memory: Option<Usage>,
    /// Local file systems, the root first.
    pub disks: Vec<Disk>,
    /// Averages of 1, 5 and 15 minutes.
    pub load: Option<[f64; 3]>,
    pub uptime_seconds: Option<u64>,
}

/// Bytes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Usage {
    pub used: u64,
    pub total: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Disk {
    pub mount: String,
    #[serde(flatten)]
    pub usage: Usage,
}

/// Processor time since the host started, in ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTimes {
    busy: u64,
    total: u64,
}

impl CpuTimes {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_ascii_whitespace();
        if fields.next() != Some("cpu") {
            return None;
        }
        // Guest time is already part of user time.
        let ticks: Vec<u64> = fields
            .take(8)
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        if ticks.len() < 4 {
            return None;
        }
        let total = ticks.iter().try_fold(0_u64, |sum, t| sum.checked_add(*t))?;
        let idle = ticks[3].checked_add(ticks.get(4).copied().unwrap_or(0))?;
        Some(Self {
            busy: total - idle,
            total,
        })
    }

    /// Absent when no time passed or the host restarted.
    fn percent_since(self, earlier: Self) -> Option<f64> {
        let total = self.total.checked_sub(earlier.total).filter(|t| *t > 0)?;
        // Waiting time may go back a little on some kernels.
        let busy = self.busy.saturating_sub(earlier.busy).min(total);
        Some(percent(busy, total))
    }
}

#[allow(clippy::cast_precision_loss)]
fn percent(part: u64, whole: u64) -> f64 {
    part as f64 * 100.0 / whole as f64
}

fn section<'a>(output: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    output
        .lines()
        .skip_while(move |line| line.strip_prefix('@') != Some(name))
        .skip(1)
        .take_while(|line| !line.starts_with('@'))
}

fn memory(output: &str) -> Option<Usage> {
    let field = |name: &str| {
        section(output, "memory").find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            let kibibytes: u64 = rest.split_ascii_whitespace().next()?.parse().ok()?;
            kibibytes.checked_mul(1024)
        })
    };
    let total = field("MemTotal").filter(|total| *total > 0)?;
    // Free memory alone would count the cache as used, so without this
    // estimate (kernels before 3.14) there is no honest answer.
    let available = field("MemAvailable")?;
    let used = total.checked_sub(available)?;
    Some(Usage {
        used,
        total,
        percent: percent(used, total),
    })
}

fn disk(line: &str) -> Option<(&str, Disk)> {
    let mut rest = line;
    let mut field = || {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace)?;
        let (field, after) = rest.split_at(end);
        rest = after;
        Some(field)
    };
    let device = field()?;
    let kibibytes = |text: &str| text.parse::<u64>().ok()?.checked_mul(1024);
    let total = kibibytes(field()?)?;
    let used = kibibytes(field()?)?;
    // Negative when only the administrator has space left.
    let available = kibibytes(field()?).unwrap_or(0);
    field()?;
    let mount = rest.trim();
    let usable = used.checked_add(available).filter(|u| *u > 0)?;
    (total > 0 && mount.starts_with('/')).then(|| {
        let mount = mount
            .chars()
            .filter(|c| !c.is_control())
            .take(MOUNT)
            .collect();
        let usage = Usage {
            used,
            total,
            percent: percent(used, usable),
        };
        (device, Disk { mount, usage })
    })
}

fn disks(output: &str) -> Vec<Disk> {
    let mut devices = Vec::new();
    let mut found = Vec::new();
    for (device, disk) in section(output, "disk").filter_map(disk) {
        let root = disk.mount == "/";
        // Memory file systems and images say nothing about space left, and
        // the same device may be mounted many times.
        let real = device.starts_with("/dev/") && !device.starts_with("/dev/loop");
        if (real || root) && !devices.contains(&device) {
            devices.push(device);
            found.push(disk);
        }
    }
    found.sort_by_key(|disk| disk.mount != "/");
    found.truncate(DISKS);
    found
}

/// Reads what [`COMMAND`] printed. `earlier` gives the start of the interval
/// that the processor usage describes.
pub fn parse(output: &[u8], earlier: Option<CpuTimes>) -> Result<(Metrics, Option<CpuTimes>)> {
    let output = String::from_utf8_lossy(output);
    if section(&output, "os").next().map(str::trim) != Some("Linux") {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "Metrics are available for Linux hosts only.",
        ));
    }
    let times = section(&output, "stat").next().and_then(CpuTimes::parse);
    let load = section(&output, "load").next().and_then(|line| {
        let mut values = line
            .split_ascii_whitespace()
            .map(|v| v.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0));
        Some([values.next()??, values.next()??, values.next()??])
    });
    let uptime = section(&output, "uptime").next().and_then(|line| {
        let seconds = line.split_ascii_whitespace().next()?;
        seconds.split('.').next()?.parse().ok()
    });
    let metrics = Metrics {
        cpu_percent: times
            .zip(earlier)
            .and_then(|(now, then)| now.percent_since(then)),
        memory: memory(&output),
        disks: disks(&output),
        load,
        uptime_seconds: uptime,
    };
    Ok((metrics, times))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const OUTPUT: &str = "\
@os
Linux
@stat
cpu  100 0 100 700 100 0 0 0 50 0
@memory
MemTotal:       8000000 kB
MemFree:         500000 kB
MemAvailable:   6000000 kB
@load
0.50 0.25 0.10 1/300 4242
@uptime
93784.12 100000.00
@disk
Filesystem     1024-blocks     Used Available Capacity Mounted on
tmpfs               800000       10    799990       1% /run
/dev/sda2           100000    45000     45000      50% /srv/my data
/dev/sda1           200000   190000         0     100% /
/dev/sda1           200000   190000         0     100% /var/lib/bind
/dev/loop3            1000     1000         0     100% /snap/x
";

    #[test]
    fn reads_a_linux_host() {
        let (metrics, first) = parse(OUTPUT.as_bytes(), None).unwrap();
        assert_eq!(metrics.cpu_percent, None, "one reading has no interval");
        let memory = metrics.memory.unwrap();
        assert_eq!((memory.used, memory.total), (2_048_000_000, 8_192_000_000));
        assert!((memory.percent - 25.0).abs() < 1e-9);
        assert_eq!(metrics.load, Some([0.5, 0.25, 0.1]));
        assert_eq!(metrics.uptime_seconds, Some(93_784));
        let mounts: Vec<_> = metrics.disks.iter().map(|d| d.mount.as_str()).collect();
        assert_eq!(mounts, ["/", "/srv/my data"]);
        assert!((metrics.disks[1].usage.percent - 50.0).abs() < 1e-9);

        let later = OUTPUT.replace("100 0 100 700 100", "130 0 120 740 110");
        let (metrics, _) = parse(later.as_bytes(), first).unwrap();
        assert!((metrics.cpu_percent.unwrap() - 50.0).abs() < 1e-9);
        // The same instant and a restarted host have no answer.
        assert_eq!(parse(OUTPUT.as_bytes(), first).unwrap().0.cpu_percent, None);
        let (_, after) = parse(later.as_bytes(), None).unwrap();
        assert_eq!(parse(OUTPUT.as_bytes(), after).unwrap().0.cpu_percent, None);
    }

    #[test]
    fn missing_values_are_absent_and_never_zero() {
        let (metrics, times) = parse(b"@os\nLinux\n", None).unwrap();
        assert_eq!(metrics, Metrics::default());
        assert!(times.is_none());
        let old = OUTPUT.replace("MemAvailable", "MemSomething");
        assert_eq!(parse(old.as_bytes(), None).unwrap().0.memory, None);
    }

    #[test]
    fn survives_hostile_output() {
        for text in ["", "@os\nDarwin\n", "'uname' is not recognized", "@os\n"] {
            let error = parse(text.as_bytes(), None).unwrap_err();
            assert_eq!(error.code, ErrorCode::Unsupported);
        }
        let huge = u64::MAX;
        let text = format!(
            "@os\nLinux\n@stat\ncpu {huge} {huge} {huge} {huge}\n@memory\nMemTotal: {huge} kB\n\
             MemAvailable: 0 kB\n@load\nNaN inf -1\n@uptime\n-5\n@disk\n\
             /dev/a {huge} {huge} {huge} 1% /\n/dev/b 10 5 5 50% /x\u{1b}[31m{}\n/dev/c\n",
            "y".repeat(5000)
        );
        let (metrics, times) = parse(text.as_bytes(), None).unwrap();
        assert!(times.is_none() && metrics.memory.is_none() && metrics.load.is_none());
        assert_eq!(metrics.uptime_seconds, None);
        assert_eq!(metrics.disks.len(), 1);
        assert_eq!(metrics.disks[0].mount.len(), MOUNT);
        assert!(!metrics.disks[0].mount.contains('\u{1b}'));
    }
}
