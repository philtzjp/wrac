use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

const PARTS_PER_MILLION: f64 = 1_000_000.0;

static AUDIO_METRICS_ENABLED: AtomicBool = AtomicBool::new(false);
static PROCESS_CALLS: AtomicU64 = AtomicU64::new(0);
static PROCESS_FRAMES: AtomicU64 = AtomicU64::new(0);
static PROCESS_BUSY_NANOS: AtomicU64 = AtomicU64::new(0);
static PROCESS_PEAK_LOAD_PPM: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioProcessTotals {
    pub calls: u64,
    pub frames: u64,
    pub busy_seconds: f64,
}

#[inline]
pub fn audio_metrics_enabled() -> bool {
    AUDIO_METRICS_ENABLED.load(Ordering::Relaxed)
}

#[inline]
pub fn record_audio_process(busy: Duration, frames: u32, sample_rate: f64) {
    if !audio_metrics_enabled() {
        return;
    }
    let busy_nanos = u64::try_from(busy.as_nanos()).unwrap_or(u64::MAX);
    PROCESS_CALLS.fetch_add(1, Ordering::Relaxed);
    PROCESS_FRAMES.fetch_add(u64::from(frames), Ordering::Relaxed);
    PROCESS_BUSY_NANOS.fetch_add(busy_nanos, Ordering::Relaxed);

    if frames == 0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
        return;
    }
    let block_seconds = f64::from(frames) / sample_rate;
    let load = busy.as_secs_f64() / block_seconds;
    let load_ppm = (load * PARTS_PER_MILLION) as u64;
    PROCESS_PEAK_LOAD_PPM.fetch_max(load_ppm, Ordering::Relaxed);
}

pub fn audio_process_totals() -> AudioProcessTotals {
    AudioProcessTotals {
        calls: PROCESS_CALLS.load(Ordering::Relaxed),
        frames: PROCESS_FRAMES.load(Ordering::Relaxed),
        busy_seconds: Duration::from_nanos(PROCESS_BUSY_NANOS.load(Ordering::Relaxed))
            .as_secs_f64(),
    }
}

pub fn take_audio_process_peak_load() -> f64 {
    PROCESS_PEAK_LOAD_PPM.swap(0, Ordering::Relaxed) as f64 / PARTS_PER_MILLION
}

#[cfg_attr(not(feature = "otel"), allow(dead_code))]
pub(crate) fn enable_audio_metrics() {
    AUDIO_METRICS_ENABLED.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_totals_and_peak_load_only_when_enabled() {
        let before = audio_process_totals();
        AUDIO_METRICS_ENABLED.store(false, Ordering::Relaxed);
        record_audio_process(Duration::from_millis(1), 480, 48_000.0);
        assert_eq!(audio_process_totals(), before);

        enable_audio_metrics();
        let _ = take_audio_process_peak_load();
        record_audio_process(Duration::from_millis(5), 480, 48_000.0);
        record_audio_process(Duration::from_millis(1), 480, 48_000.0);
        let after = audio_process_totals();
        assert_eq!(after.calls - before.calls, 2);
        assert_eq!(after.frames - before.frames, 960);
        assert!((take_audio_process_peak_load() - 0.5).abs() < 1e-6);
        assert_eq!(take_audio_process_peak_load(), 0.0);
    }
}
