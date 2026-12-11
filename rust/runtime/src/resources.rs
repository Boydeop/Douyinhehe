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
        Ok(value) if !value.is_empty() => parse_thread_count(&value, available_cpus()),
        _ => Ok(available_cpus().min(2)),
    }
}

// CPython 3.12 uses Unicode 15 decimal digits for int(str); ASCII underscores
// are permitted only between digits. Keep this separate from str.strip(),
// whose C0 separators are not valid numeric whitespace.
fn parse_thread_count(value: &str, maximum: usize) -> Result<usize, RuntimeError> {
    const ZEROES: &[u32] = &[
        0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
        0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
        0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0,
        0xff10, 0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0,
        0x11650, 0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x11f50, 0x16a60,
        0x16ac0, 0x16b50, 0x1d7ce, 0x1d7d8, 0x1d7e2, 0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0,
        0x1e950, 0x1fbf0,
    ];
    let invalid = || RuntimeError::Failed("DOUYINHEHE_CPU_THREADS cần là số nguyên.".into());
    let out_of_range =
        || RuntimeError::Failed("DOUYINHEHE_CPU_THREADS vượt tài nguyên máy.".into());
    let value = value.trim();
    let negative = value.starts_with('-');
    let value = value.strip_prefix(['+', '-']).unwrap_or(value);
    let digits: Vec<Option<u32>> = value
        .chars()
        .map(|c| {
            ZEROES.iter().find_map(|&zero| {
                (u32::from(c) >= zero && u32::from(c) < zero + 10).then(|| u32::from(c) - zero)
            })
        })
        .collect();
    if digits.is_empty() {
        return Err(invalid());
    }
    let chars: Vec<char> = value.chars().collect();
    let mut number = Some(0usize);
    for (index, digit) in digits.iter().enumerate() {
        if let Some(digit) = digit {
            number = number
                .and_then(|n| n.checked_mul(10))
                .and_then(|n| n.checked_add(*digit as usize));
        } else if chars[index] != '_'
            || index == 0
            || index + 1 == digits.len()
            || digits[index - 1].is_none()
            || digits[index + 1].is_none()
        {
            return Err(invalid());
        }
    }
    match number {
        Some(number) if !negative && number >= 1 && number <= maximum => Ok(number),
        _ => Err(out_of_range()),
    }
}

#[cfg(test)]
mod numeric_environment_tests {
    #[test]
    fn python_integer_spelling_is_preserved() {
        for value in ["1", "+1", " 1 ", "١", "１", "0_1", "1", " 1 "] {
            assert_eq!(
                super::parse_thread_count(value, 8).expect("valid integer"),
                1
            );
        }
        for value in ["", " ", "1", "1__0", "_1", "1_", "1.0", "--1"] {
            assert!(
                super::parse_thread_count(value, 8)
                    .expect_err("invalid integer")
                    .to_string()
                    .contains("số nguyên")
            );
        }
        for value in ["-1", "0", "9", "184467440737095516160000"] {
            assert!(
                super::parse_thread_count(value, 8)
                    .expect_err("range")
                    .to_string()
                    .contains("tài nguyên")
            );
        }
    }
}
