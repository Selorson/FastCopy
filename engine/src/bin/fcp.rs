//! Bản dòng lệnh của engine, dùng để test và đo.

use engine::{job::run, types::*};
use std::{path::PathBuf, process::ExitCode, sync::atomic::AtomicBool};

const USAGE: &str = "fcp <nguồn>... <đích> [--no-verify] [--conflict overwrite|keep|skip]";

fn parse() -> Option<(Vec<PathBuf>, PathBuf, Options)> {
    let mut paths = vec![];
    let mut opt = Options {
        verify: true,
        conflict: ConflictPolicy::KeepBoth,
    };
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
            Some(s) if s.starts_with("--") => return None,
            _ => paths.push(PathBuf::from(a)),
        }
    }
    let dest = paths.pop()?;
    (!paths.is_empty()).then_some((paths, dest, opt))
}

fn main() -> ExitCode {
    let Some((sources, dest, opt)) = parse() else {
        eprintln!("Cách dùng: {USAGE}");
        return ExitCode::FAILURE;
    };
    let r = run(&sources, &dest, &opt, &AtomicBool::new(false), &|_| {});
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
