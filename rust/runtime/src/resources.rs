use crate::RuntimeError;
use std::sync::atomic::{AtomicUsize, Ordering};

static CONFIGURED: AtomicUsize = AtomicUsize::new(0);

pub fn available_cpus() -> usize {
    let mut cpus = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    if let Ok(text) = std::fs::read_to_string("/sys/fs/cgroup/cpu.max") {
        let words: Vec<_> = text.split_whitespace().collect();
        if let [quota, period] = words.as_slice()
            && let (Ok(quota), Ok(period)) = (quota.parse::<usize>(), period.parse::<usize>())
            && let Some(allowed) = quota.checked_div(period)
        {
            cpus = cpus.min(allowed.max(1));
        }
    }
    cpus.max(1)
}

pub fn configure_threads(value: usize) -> Result<(), RuntimeError> {
    if !(1..=available_cpus()).contains(&value) {
        return Err(RuntimeError::Failed(format!(
            "Số CPU thread cần trong khoảng 1–{}.",
            available_cpus()
        )));
    }
    CONFIGURED.store(value, Ordering::Release);
    Ok(())
}

pub fn cpu_threads() -> Result<usize, RuntimeError> {
    let configured = CONFIGURED.load(Ordering::Acquire);
    if configured > 0 {
        return Ok(configured);
    }
    match std::env::var("DOUYINHEHE_CPU_THREADS") {
        Ok(value) if !value.is_empty() => {
            let number = value.trim().parse().map_err(|_| {
                RuntimeError::Failed("DOUYINHEHE_CPU_THREADS cần là số nguyên.".into())
            })?;
            if !(1..=available_cpus()).contains(&number) {
                return Err(RuntimeError::Failed(
                    "DOUYINHEHE_CPU_THREADS vượt tài nguyên máy.".into(),
                ));
            }
            Ok(number)
        }
        _ => Ok(available_cpus().min(2)),
    }
}
