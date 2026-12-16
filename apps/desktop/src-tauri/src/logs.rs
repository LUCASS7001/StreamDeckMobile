//! Structured logging to daily files (kept 7 days) plus a tail reader for the log viewer.

use std::path::Path;

use serde::Serialize;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter};

const PREFIX: &str = "sdm";

pub fn init(dir: &Path) -> Option<WorkerGuard> {
    let _ = std::fs::create_dir_all(dir);
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix(PREFIX)
        .filename_suffix("log")
        .max_log_files(7)
        .build(dir)
        .ok()?;
    let (file, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().json().with_writer(file).with_current_span(false))
        .with(fmt::layer().with_writer(std::io::stderr))
        .try_init();
    // Panics end up in the log instead of vanishing with the window.
    std::panic::set_hook(Box::new(|info| {
        tracing::error!(panic = %info, "unexpected crash");
    }));
    Some(guard)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub time: String,
    pub level: String,
    pub message: String,
    pub fields: String,
}

/// The last `n` entries of the newest log file, oldest first.
pub fn tail(dir: &Path, n: usize) -> Vec<LogLine> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let newest = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(PREFIX))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    let Some(file) = newest else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(file.path()) else { return Vec::new() };
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .filter_map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            let mut fields = v.get("fields")?.as_object()?.clone();
            let message = fields.remove("message").and_then(|m| m.as_str().map(str::to_owned)).unwrap_or_default();
            let rest = fields
                .iter()
                .map(|(k, v)| format!("{k}={}", v.as_str().map_or_else(|| v.to_string(), str::to_owned)))
                .collect::<Vec<_>>()
                .join("  ");
            Some(LogLine {
                time: v.get("timestamp")?.as_str()?.to_owned(),
                level: v.get("level")?.as_str()?.to_owned(),
                message,
                fields: rest,
            })
        })
        .collect()
}
