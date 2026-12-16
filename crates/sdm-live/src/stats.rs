//! CPU, RAM and (NVIDIA) GPU readings.

use std::sync::{Mutex, OnceLock};

use sdm_actions::{opt_str, Action, ActionError, ActionMeta, Ctx, LiveCtx, Params};
use sdm_core::{Live, Tone};
use sysinfo::System;

use crate::param;

pub struct SystemStats {
    /// `None` when the OS refused to hand out readings.
    sys: Mutex<Option<System>>,
}

impl SystemStats {
    pub fn new() -> Self {
        let mut sys = System::new().map_err(|e| tracing::warn!(error = %e, "no system readings")).ok();
        // CPU load is the change between two samples: take the first one now, so the first
        // reading on the phone is real instead of 0 or 100%.
        if let Some(s) = sys.as_mut() {
            s.refresh_cpu_usage();
        }
        Self { sys: Mutex::new(sys) }
    }
}

#[cfg(windows)]
fn nvml() -> Option<&'static nvml_wrapper::Nvml> {
    static NVML: OnceLock<Option<nvml_wrapper::Nvml>> = OnceLock::new();
    NVML.get_or_init(|| {
        nvml_wrapper::Nvml::init().map_err(|e| tracing::debug!(error = %e, "no NVIDIA GPU readings")).ok()
    })
    .as_ref()
}

#[cfg(not(windows))]
fn nvml() -> Option<&'static ()> {
    static NONE: OnceLock<()> = OnceLock::new();
    let _ = &NONE;
    None
}

/// (percent 0..100, detail line) for the GPU metrics.
#[cfg(windows)]
fn gpu(metric: &str) -> Option<(f32, String)> {
    use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
    let dev = nvml()?.device_by_index(0).ok()?;
    match metric {
        "gpu" => {
            let u = dev.utilization_rates().ok()?;
            Some((u.gpu as f32, "GPU".into()))
        }
        "vram" => {
            let m = dev.memory_info().ok()?;
            let gb = |b: u64| b as f64 / 1024f64.powi(3);
            Some((
                (m.used as f64 / m.total.max(1) as f64 * 100.0) as f32,
                format!("{:.1} of {:.0} GB", gb(m.used), gb(m.total)),
            ))
        }
        _ => {
            let t = dev.temperature(TemperatureSensor::Gpu).ok()?;
            Some((t as f32, "GPU temp".into()))
        }
    }
}

#[cfg(not(windows))]
fn gpu(_: &str) -> Option<(f32, String)> {
    let _ = nvml();
    None
}

impl Action for SystemStats {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "system.stats",
            name: "PC stats",
            category: "System",
            description: "Shows CPU, memory or graphics card load live. Opens Task Manager on press.",
            params: vec![param("metric", "Show", "choice:cpu|ram|gpu|vram|gputemp", true)],
            live_ms: 2000,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, _: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        ctx.platform.shell_open("taskmgr.exe", None, None)
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        let metric = opt_str(p, "metric").unwrap_or("cpu");
        let (pct, sub) = match metric {
            "cpu" => {
                let mut guard = self.sys.lock().ok()?;
                let s = guard.as_mut()?;
                s.refresh_cpu_usage();
                (s.global_cpu_usage(), "CPU".to_owned())
            }
            "ram" => {
                let mut guard = self.sys.lock().ok()?;
                let s = guard.as_mut()?;
                s.refresh_memory();
                let gb = |b: u64| b as f64 / 1024f64.powi(3);
                let (used, total) = (s.used_memory(), s.total_memory().max(1));
                ((used as f64 / total as f64 * 100.0) as f32, format!("{:.1} of {:.0} GB", gb(used), gb(total)))
            }
            m => match gpu(m) {
                Some(r) => r,
                None => return Some(Live { sub: Some("No NVIDIA GPU".into()), ..Live::default() }),
            },
        };
        let temp = metric == "gputemp";
        let hot = if temp { pct >= 83.0 } else { pct >= 90.0 };
        Some(Live {
            text: Some(if temp { format!("{pct:.0}°C") } else { format!("{pct:.0}%") }),
            sub: Some(sub),
            progress: Some((pct / 100.0).clamp(0.0, 1.0)),
            tone: hot.then_some(Tone::Warn),
            ..Live::default()
        })
    }
}
