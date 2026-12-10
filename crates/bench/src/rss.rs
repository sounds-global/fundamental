#[cfg(target_os = "linux")]
use std::fs::read_to_string;
use std::path::Path;
#[cfg(not(target_os = "linux"))]
use std::process::{Command, id};

use crate::BenchError;

/// How much memory this process holds resident, as the kernel counts it.
///
/// Read in kilobytes, from `VmRSS` on Linux and from `ps` elsewhere, not `statm` pages: the
/// page size is not 4 KiB everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rss {
    bytes: u64,
}

impl Rss {
    /// This process's resident memory now: from `/proc/self/status` on Linux, and from
    /// `ps -o rss=` where there is no `/proc` (macOS).
    ///
    /// # Errors
    ///
    /// [`BenchError::Io`] when the status file or `ps` cannot be read, and
    /// [`BenchError::NoResidentSet`] when what they state holds no resident size.
    pub fn now() -> Result<Self, BenchError> {
        read_now()
    }

    /// The resident memory a `/proc/<pid>/status` text states.
    ///
    /// # Errors
    ///
    /// [`BenchError::NoResidentSet`] when it has no readable `VmRSS` line.
    pub fn from_status(status: &str) -> Result<Self, BenchError> {
        status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|value| value.trim().strip_suffix("kB"))
            .and_then(Self::from_kilobytes)
            .ok_or(BenchError::NoResidentSet)
    }

    /// The resident memory `ps -o rss=` states: a number of kilobytes.
    ///
    /// # Errors
    ///
    /// [`BenchError::NoResidentSet`] when it states no number.
    pub fn from_ps(output: &str) -> Result<Self, BenchError> {
        Self::from_kilobytes(output).ok_or(BenchError::NoResidentSet)
    }

    fn from_kilobytes(text: &str) -> Option<Self> {
        text.trim().parse::<u64>().ok().map(|kilobytes| Self {
            bytes: kilobytes * 1024,
        })
    }

    /// The size in bytes.
    #[must_use]
    pub fn bytes(self) -> u64 {
        self.bytes
    }
}

#[cfg(target_os = "linux")]
fn read_now() -> Result<Rss, BenchError> {
    let path = Path::new("/proc/self/status");
    let status = read_to_string(path).map_err(|error| BenchError::io(path, &error))?;
    Rss::from_status(&status)
}

#[cfg(not(target_os = "linux"))]
fn read_now() -> Result<Rss, BenchError> {
    let path = Path::new("ps");
    let pid = id();
    let output = Command::new(path)
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .map_err(|error| BenchError::io(path, &error))?;
    if !output.status.success() {
        return Err(BenchError::Io {
            path: "ps".to_owned(),
            cause: format!("it ended with {}", output.status),
        });
    }
    Rss::from_ps(&String::from_utf8_lossy(&output.stdout))
}
