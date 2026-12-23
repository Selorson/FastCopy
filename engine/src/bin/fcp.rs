//! Bản dòng lệnh của engine, dùng để test và đo.

use engine::{
    job::{Tuning, run_tuned},
    types::*,
};
use std::{path::PathBuf, process::ExitCode, sync::atomic::AtomicBool};

const USAGE: &str = "fcp <nguồn>... <đích> [--no-verify] [--conflict overwrite|keep|skip]";

fn parse() -> Option<(Vec<PathBuf>, PathBuf, Options, Tuning)> {
    let mut paths = vec![];
    let mut opt = Options {
        verify: true,
        conflict: ConflictPolicy::KeepBoth,
    };
    let mut tuning = Tuning::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next()?.into_string().ok();
        match a.to_str() {
            Some("--no-verify") => opt.verify = false,
            Some("--conflict") => {
                opt.conflict = match value()?.as_str() {
                    "overwrite" => ConflictPolicy::Overwrite,
                    "keep" => ConflictPolicy::KeepBoth,
                    "skip" => ConflictPolicy::Skip,
                    _ => return None,
                }
            }
            Some("--workers") => tuning.workers = Some(value()?.parse().ok()?),
            Some("--small-limit") => tuning.small_limit = value()?.parse().ok()?,
            Some(s) if s.starts_with("--") => return None,
            _ => paths.push(PathBuf::from(a)),
        }
    }
    let dest = paths.pop()?;
    (!paths.is_empty()).then_some((paths, dest, opt, tuning))
}

fn main() -> ExitCode {
    let Some((sources, dest, opt, tuning)) = parse() else {
        eprintln!("Cách dùng: {USAGE}");
        return ExitCode::FAILURE;
    };
    let r = run_tuned(
        &sources,
        &dest,
        &opt,
        &AtomicBool::new(false),
        &|_| {},
        tuning,
    );
    for e in &r.errors {
        eprintln!("LỖI {}: {}", e.path, e.message);
    }
    for p in &r.ignored {
        eprintln!("BỎ QUA {p}");
    }
    let checked = if r.verified {
        "đã kiểm tra"
    } else {
        "CHƯA kiểm tra"
    };
    println!(
        "{:?}: chép {} file ({} byte, {checked}), bỏ qua {} file đã có, {} file trùng tên, {} lỗi, {} ms",
        r.status,
        r.copied,
        r.bytes,
        r.identical,
        r.skipped_conflicts,
        r.errors.len(),
        r.elapsed_ms
    );
    if r.status == Status::Done && r.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
