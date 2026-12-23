//! Chạy cả đợt chép: chọn cách chép, chia việc, báo tiến độ, huỷ, báo cáo.

use crate::{
    copy_file::{CopyError, Ctx, Transfer, copy_one},
    message,
    plan::{canonical, check, crosses_volume, plan, preview},
    scan::scan,
    types::*,
    win::{self, AwakeGuard},
};
use std::{
    collections::{BTreeMap, VecDeque},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use xxhash_rust::xxh3::xxh3_64;

const EMIT_EVERY: Duration = Duration::from_millis(100);
const SPEED_WINDOW: Duration = Duration::from_secs(3);

/// Các con số dưới đây chốt từ phép đo trên máy thật, xem bảng trong bản thiết kế.
const SMALL_LIMIT: u64 = 1 << 20;
/// Nhiều yêu cầu cùng lúc cho ổ tự sắp thứ tự, có lợi cả khi nguồn là HDD.
const SMALL_WORKERS: usize = 32;
/// Từ `SMALL_LIMIT` tới đây: vẫn đọc cả file vào RAM nhưng ít luồng hơn.
pub const MEDIUM_LIMIT: u64 = 16 << 20;

/// Cách chép file lớn và số file vừa chép cùng lúc.
pub fn strategy(src: &DiskInfo, dst: &DiskInfo) -> (Transfer, usize) {
    let same_disk = src.disks.iter().any(|d| dst.disks.contains(d));
    if same_disk && src.kind == DriveKind::Hdd {
        (Transfer::Alternate, 1)
    } else {
        (Transfer::Parallel, 4)
    }
}

/// Hai cửa sổ cùng chép vào một chỗ sẽ xoá và đổi tên file tạm của nhau. Khoá tự nhả khi app tắt.
/// Khoá riêng thư mục đích, khoá chung các thư mục cha: đích lồng nhau cũng bị chặn.
fn claim(dest: &Path) -> Result<Vec<fs::File>, Status> {
    let stopped = |reason| Status::Stopped { reason };
    let failed = |e: std::io::Error| stopped(message(&e));
    let locks = std::env::temp_dir().join("fastcopy-locks");
    fs::create_dir_all(&locks).map_err(failed)?;
    let dest = canonical(dest);
    let mut held = vec![];
    for dir in dest.ancestors() {
        let name = xxh3_64(dir.to_string_lossy().to_lowercase().as_bytes());
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(locks.join(format!("{name:016x}")))
            .map_err(failed)?;
        let got = if dir == dest {
            file.try_lock()
        } else {
            file.try_lock_shared()
        };
        match got {
            Ok(()) => held.push(file),
            Err(fs::TryLockError::Error(e)) => return Err(failed(e)),
            Err(fs::TryLockError::WouldBlock) => {
                return Err(stopped(
                    "Một cửa sổ FastCopy khác đang chép vào đích này. Hãy đợi xong rồi chạy lại."
                        .into(),
                ));
            }
        }
    }
    Ok(held)
}

/// Lỗi là trạng thái kết thúc của đợt chép.
fn make_plan(
    sources: &[PathBuf],
    dest: &Path,
    policy: ConflictPolicy,
    cancel: &AtomicBool,
) -> Result<(Plan, DiskInfo, Option<Problem>), Status> {
    let stopped = |reason| Status::Stopped { reason };
    if sources.is_empty() {
        return Err(stopped(Problem::NoSource.to_string()));
    }
    let disk = win::disk_info(dest).map_err(|e| stopped(message(&e)))?;
    let plan = plan(scan(sources, cancel), dest, policy, cancel);
    if cancel.load(Relaxed) {
        return Err(Status::Cancelled);
    }
    let problem = check(sources, dest, &plan, &disk);
    Ok((plan, disk, problem))
}

/// Mọi đường dẫn suy ra sau đó đều giữ nguyên dạng `\\?\` này.
fn verbatim(sources: &[PathBuf], dest: &Path) -> Result<(Vec<PathBuf>, PathBuf), Status> {
    let sources: std::io::Result<Vec<_>> = sources.iter().map(|s| win::verbatim(s)).collect();
    sources
        .and_then(|s| Ok((s, win::verbatim(dest)?)))
        .map_err(|e| Status::Stopped {
            reason: message(&e),
        })
}

pub fn prepare(sources: &[PathBuf], dest: &Path) -> Preview {
    let planned = verbatim(sources, dest).and_then(|(sources, dest)| {
        make_plan(
            &sources,
            &dest,
            ConflictPolicy::KeepBoth,
            &AtomicBool::new(false),
        )
    });
    match planned {
        Ok((plan, _, problem)) => preview(&plan, problem),
        Err(Status::Stopped { reason }) => Preview {
            problem: Some(reason),
            ..Default::default()
        },
        Err(_) => Preview::default(),
    }
}

struct Meter {
    done: i64,
    files_done: u64,
    current: String,
    last_emit: Option<Instant>,
    samples: VecDeque<(Instant, i64)>,
}

struct Job<'a> {
    dest: &'a Path,
    verify: bool,
    durable_rename: bool,
    cancel: &'a AtomicBool,
    on_progress: &'a (dyn Fn(Progress) + Sync),
    work_total: u64,
    files_total: u64,
    meter: Mutex<Meter>,
    outcome: Mutex<Outcome>,
}

#[derive(Default)]
struct Outcome {
    copied: u64,
    bytes: u64,
    /// Thư mục chắc chắn tạo được file, để `finish` dùng.
    last_dir: Option<PathBuf>,
    errors: Vec<FileError>,
    cancelled: bool,
    fatal: Option<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Job<'_> {
    fn update(&self, force: bool, change: impl FnOnce(&mut Meter)) {
        let mut m = lock(&self.meter);
        change(&mut m);
        let now = Instant::now();
        if !force && m.last_emit.is_some_and(|t| now - t < EMIT_EVERY) {
            return;
        }
        m.last_emit = Some(now);
        let done = m.done;
        m.samples.push_back((now, done));
        while m.samples.len() > 2 && now - m.samples[0].0 > SPEED_WINDOW {
            m.samples.pop_front();
        }
        let (t0, d0) = m.samples[0];
        let secs = (now - t0).as_secs_f64();
        let speed = if secs > 0.0 {
            (done - d0).max(0) as f64 / secs
        } else {
            0.0
        };
        (self.on_progress)(Progress {
            work_done: (done.max(0) as u64).min(self.work_total),
            work_total: self.work_total,
            files_done: m.files_done,
            files_total: self.files_total,
            bytes_per_sec: speed as u64,
            current: m.current.clone(),
        });
    }

    /// `false` nghĩa là phải dừng cả đợt.
    fn may_continue(&self) -> bool {
        let mut o = lock(&self.outcome);
        if self.cancel.load(Relaxed) {
            o.cancelled = true;
        }
        !o.cancelled && o.fatal.is_none()
    }

    fn fatal_reason(&self, src: &Path, e: &std::io::Error) -> Option<String> {
        const GONE: &str = "đã bị ngắt kết nối. Cắm lại rồi bấm Chạy lại.";
        // Ổ bị rút có thể trả về nhiều mã lỗi khác nhau, nên hỏi thẳng xem gốc ổ còn không.
        let gone = |p: &Path| p.ancestors().last().is_some_and(|root| !root.exists());
        if gone(self.dest) {
            Some(format!("Ổ đích {GONE}"))
        } else if gone(src) {
            Some(format!("Ổ nguồn {GONE}"))
        } else if win::is_fatal(e) {
            Some(message(e))
        } else {
            None
        }
    }

    fn copy(&self, p: &PlannedCopy, transfer: Transfer) {
        let name = p
            .item
            .rel
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.update(false, |m| m.current = name);
        let counted = AtomicI64::new(0);
        let work = |n: i64| {
            counted.fetch_add(n, Relaxed);
            self.update(false, |m| m.done += n);
        };
        let ctx = Ctx {
            verify: self.verify,
            durable_rename: self.durable_rename,
            cancel: self.cancel,
            work: &work,
            hook: None,
        };
        let result = copy_one(p, transfer, &ctx);

        let text = match &result {
            Ok(()) => None,
            Err(CopyError::Cancelled) => {
                lock(&self.outcome).cancelled = true;
                return;
            }
            Err(CopyError::SourceChanged) => {
                Some("File nguồn bị thay đổi trong lúc chép.".to_string())
            }
            Err(CopyError::VerifyFailed) => Some(
                "Dữ liệu ghi xuống ổ đích bị sai, đã thử lại một lần. Ổ đích có thể đang hỏng."
                    .into(),
            ),
            Err(CopyError::Io(e) | CopyError::Dest(e)) => {
                if let Some(reason) = self.fatal_reason(&p.item.src, e) {
                    lock(&self.outcome).fatal.get_or_insert(reason);
                }
                Some(message(e))
            }
        };
        {
            let mut o = lock(&self.outcome);
            match text {
                None => {
                    o.copied += 1;
                    o.bytes += p.item.size;
                    o.last_dir = p.dst.parent().map(Path::to_path_buf);
                }
                Some(message) => {
                    o.errors.push(FileError {
                        path: crate::show(match &result {
                            Err(CopyError::Dest(_)) => &p.dst,
                            _ => &p.item.src,
                        }),
                        message,
                    });
                }
            }
        }
        // File lỗi hoặc đổi cỡ vẫn phải chiếm đúng phần của nó trên thanh tiến độ.
        let rest = work_of(p.item.size, self.verify) as i64 - counted.load(Relaxed);
        self.update(false, |m| {
            m.done += rest;
            m.files_done += 1;
        });
    }

    fn run_pool(&self, copies: &[&PlannedCopy], workers: usize) {
        let next = AtomicUsize::new(0);
        thread::scope(|s| {
            for _ in 0..workers.min(copies.len()) {
                s.spawn(|| {
                    while let Some(p) = copies.get(next.fetch_add(1, Relaxed)) {
                        if !self.may_continue() {
                            break;
                        }
                        self.copy(p, Transfer::Small);
                    }
                });
            }
        });
    }

    fn run_group(
        &self,
        copies: &[PlannedCopy],
        (large_transfer, medium_workers): (Transfer, usize),
    ) {
        let (mut small, mut medium, mut large) = (vec![], vec![], vec![]);
        for c in copies {
            match c.item.size {
                ..SMALL_LIMIT => small.push(c),
                SMALL_LIMIT..MEDIUM_LIMIT => medium.push(c),
                _ => large.push(c),
            }
        }
        self.run_pool(&small, SMALL_WORKERS);
        self.run_pool(&medium, medium_workers);
        for p in large {
            if !self.may_continue() {
                break;
            }
            self.copy(p, large_transfer);
        }
    }

    /// Chỉ được báo xong khi các lần đổi tên cũng đã nằm trên đĩa.
    fn finish(&self) {
        let last_dir = lock(&self.outcome).last_dir.take();
        let Some(dir) = last_dir.filter(|_| !self.durable_rename) else {
            return;
        };
        if let Err(e) = win::sync_volume(&dir) {
            let reason = self
                .fatal_reason(self.dest, &e)
                .unwrap_or_else(|| message(&e));
            lock(&self.outcome).fatal.get_or_insert(reason);
        }
    }
}

fn work_of(size: u64, verify: bool) -> u64 {
    if verify { size * 2 } else { size }
}

pub fn run(
    sources: &[PathBuf],
    dest: &Path,
    opt: &Options,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(Progress) + Sync),
) -> Report {
    let start = Instant::now();
    let _awake = AwakeGuard::new();
    let mut report = Report {
        status: Status::Done,
        copied: 0,
        bytes: 0,
        identical: 0,
        skipped_conflicts: 0,
        ignored: vec![],
        errors: vec![],
        verified: opt.verify,
        eject_hint: false,
        elapsed_ms: 0,
    };
    let planned = verbatim(sources, dest).and_then(|(sources, dest)| {
        let claimed = claim(&dest)?;
        match make_plan(&sources, &dest, opt.conflict, cancel)? {
            (plan, disk, None) => Ok((plan, disk, dest, claimed)),
            (.., Some(p)) => Err(Status::Stopped {
                reason: p.to_string(),
            }),
        }
    });
    // Giữ khoá tới hết hàm.
    let (plan, disk, dest, _claimed) = match planned {
        Ok(x) => x,
        Err(status) => {
            report.status = status;
            return report;
        }
    };

    let job = Job {
        dest: &dest,
        verify: opt.verify,
        durable_rename: disk.fs != "NTFS" || crosses_volume(&plan, &dest),
        cancel,
        on_progress,
        work_total: work_of(plan.bytes, opt.verify),
        files_total: plan.copies.len() as u64,
        meter: Mutex::new(Meter {
            done: 0,
            files_done: 0,
            current: String::new(),
            last_emit: None,
            samples: VecDeque::new(),
        }),
        outcome: Mutex::new(Outcome {
            errors: plan.errors,
            ..Default::default()
        }),
    };
    job.update(true, |_| {});

    for dir in std::iter::once(&dest).chain(plan.dirs.iter().map(|d| &d.dst)) {
        if let Err(e) = fs::create_dir_all(dir) {
            let mut o = lock(&job.outcome);
            o.fatal = o.fatal.take().or(job.fatal_reason(&dest, &e));
            o.errors.push(FileError {
                path: crate::show(dir),
                message: message(&e),
            });
        }
    }

    // Kéo thả từ nhiều ổ cùng lúc: mỗi ổ nguồn có cách chép riêng.
    let mut groups: BTreeMap<OsString, Vec<PlannedCopy>> = BTreeMap::new();
    for c in plan.copies {
        let root = c.item.src.components().next().map(|r| r.as_os_str().into());
        groups.entry(root.unwrap_or_default()).or_default().push(c);
    }
    for copies in groups.values() {
        let how = win::disk_info(&copies[0].item.src)
            .map_or((Transfer::Parallel, 1), |src| strategy(&src, &disk));
        job.run_group(copies, how);
    }
    job.finish();
    // Sau cùng, vì mỗi file thêm vào đều đổi ngày sửa của thư mục. Không đặt được thì dữ liệu vẫn đủ.
    for d in &plan.dirs {
        let _ = win::copy_dir_times(&d.src, &d.dst, d.real.is_none());
    }
    job.update(true, |_| {});

    let o = job.outcome.into_inner().unwrap_or_else(|e| e.into_inner());
    report.status = match o.fatal {
        Some(reason) => Status::Stopped { reason },
        None if o.cancelled => Status::Cancelled,
        None => Status::Done,
    };
    report.copied = o.copied;
    report.bytes = o.bytes;
    report.errors = o.errors;
    report.identical = plan.identical;
    report.skipped_conflicts = plan.skipped_conflicts;
    report.ignored = plan.ignored;
    report.eject_hint = disk.removable && o.copied > 0 && dest.exists();
    report.elapsed_ms = start.elapsed().as_millis() as u64;
    report
}
