use engine::{
    copy_file::Transfer,
    job::{MEDIUM_LIMIT, prepare, run, strategy},
    types::*,
};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Instant,
};

const MB: usize = 1 << 20;
const VERIFIED: Options = Options {
    verify: true,
    conflict: ConflictPolicy::KeepBoth,
};

struct T {
    dir: tempfile::TempDir,
}

impl T {
    fn new() -> Self {
        let t = T {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(t.src().join("rong")).unwrap();
        fs::create_dir_all(t.src().join("nho")).unwrap();
        t
    }
    /// 300 file nhỏ, 1 file 20 MB, 1 thư mục rỗng.
    fn tree() -> Self {
        let t = Self::new();
        for i in 0..300usize {
            fs::write(t.src().join(format!("nho/{i}.txt")), vec![i as u8; i * 37]).unwrap();
        }
        let big: Vec<u8> = (0..20 << 20).map(|i: usize| (i / 7) as u8).collect();
        fs::write(t.src().join("to.bin"), big).unwrap();
        t
    }
    fn src(&self) -> PathBuf {
        self.dir.path().join("Nguồn")
    }
    fn dst(&self) -> PathBuf {
        self.dir.path().join("dich")
    }
    fn run(&self) -> Report {
        run(
            &[self.src()],
            &self.dst(),
            &VERIFIED,
            &AtomicBool::new(false),
            &|_| {},
        )
    }
}

fn files(root: &Path) -> Vec<PathBuf> {
    let (mut out, mut stack) = (vec![], vec![root.to_path_buf()]);
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(d).into_iter().flatten() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p)
            } else {
                out.push(p)
            }
        }
    }
    out
}

fn assert_same_tree(a: &Path, b: &Path) {
    let rel = |r: &Path| {
        let mut v: Vec<_> = files(r)
            .iter()
            .map(|p| p.strip_prefix(r).unwrap().to_path_buf())
            .collect();
        v.sort();
        v
    };
    assert_eq!(rel(a), rel(b));
    for p in rel(a) {
        assert!(
            fs::read(a.join(&p)).unwrap() == fs::read(b.join(&p)).unwrap(),
            "{p:?}"
        );
    }
}

#[test]
fn strategy_table() {
    let d = |n, kind| DiskInfo {
        disks: vec![n],
        kind,
        removable: false,
        remote: false,
        fs: "NTFS".into(),
        label: String::new(),
        free: 1,
        total: 1,
    };
    use DriveKind::*;
    assert_eq!(strategy(&d(0, Hdd), &d(0, Hdd)), (Transfer::Alternate, 1));
    assert_eq!(strategy(&d(1, Ssd), &d(0, Hdd)), (Transfer::Parallel, 4));
    assert_eq!(strategy(&d(0, Hdd), &d(1, Ssd)), (Transfer::Parallel, 4));
    assert_eq!(strategy(&d(1, Ssd), &d(1, Ssd)), (Transfer::Parallel, 4));
}

#[test]
fn tree_roundtrip() {
    let t = T::tree();
    let r = t.run();
    assert_eq!(r.status, Status::Done);
    assert_eq!((r.copied, r.errors.len(), r.verified), (301, 0, true));
    assert_same_tree(&t.src(), &t.dst().join("Nguồn"));
    assert!(t.dst().join("Nguồn").join("rong").is_dir());
}

#[test]
fn rerun_skips_all() {
    let t = T::tree();
    t.run();
    let p = prepare(&[t.src()], &t.dst());
    assert_eq!(
        (p.files, p.bytes, p.identical, p.conflicts, p.problem),
        (0, 0, 301, 0, None)
    );
    let r = t.run();
    assert_eq!((r.copied, r.identical), (0, 301));
}

#[test]
fn one_bad_file_does_not_stop() {
    let t = T::tree();
    let locked = t.src().join("nho/7.txt");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let r = t.run();
    drop(held);
    assert_eq!(r.status, Status::Done);
    assert_eq!((r.copied, r.errors.len()), (300, 1));
    assert!(r.errors[0].path.ends_with("7.txt"));
    assert_eq!(
        r.errors[0].message,
        "File đang được chương trình khác dùng."
    );
}

#[test]
fn cancel_stops() {
    let t = T::tree();
    let cancel = AtomicBool::new(false);
    let r = run(&[t.src()], &t.dst(), &VERIFIED, &cancel, &|_| {
        cancel.store(true, SeqCst)
    });
    assert_eq!(r.status, Status::Cancelled);
    assert!(r.copied < 301);
    assert!(
        files(&t.dst())
            .iter()
            .all(|p| p.extension().unwrap() != "fcpart")
    );
}

#[test]
fn problem_never_writes() {
    let t = T::tree();
    let before = files(&t.src()).len();
    let inside = t.src().join("trong");
    let r = run(
        &[t.src()],
        &inside,
        &VERIFIED,
        &AtomicBool::new(false),
        &|_| {},
    );
    assert!(matches!(r.status, Status::Stopped { .. }));
    assert_eq!(files(&t.src()).len(), before);
    assert!(!inside.exists());
}

#[test]
fn progress_is_sane() {
    let t = T::tree();
    // File lỗi cũng phải được tính là đã xong, nếu không thanh tiến độ không bao giờ đầy.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(t.src().join("nho/9.txt"))
        .unwrap();
    let seen = Mutex::new(vec![]);
    let start = Instant::now();
    run(
        &[t.src()],
        &t.dst(),
        &VERIFIED,
        &AtomicBool::new(false),
        &|p| seen.lock().unwrap().push(p),
    );
    let secs = start.elapsed().as_secs_f64();
    drop(held);
    let seen = seen.into_inner().unwrap();
    assert!(seen.iter().all(|p| p.work_done <= p.work_total));
    assert!(seen.windows(2).all(|w| w[0].files_done <= w[1].files_done));
    let last = seen.last().unwrap();
    assert_eq!((last.work_done, last.files_done), (last.work_total, 301));
    // Tối đa 10 lần mỗi giây, cộng lần đầu và lần cuối.
    assert!(
        seen.len() as f64 <= secs * 10.0 + 2.0,
        "{} lần trong {secs} s",
        seen.len()
    );
}

#[test]
fn problem_text_is_readable() {
    let t = T::tree();
    let p = prepare(&[t.src()], &t.src());
    assert_eq!(
        p.problem.unwrap(),
        "Thư mục đích đang nằm trong nguồn. Hãy chọn đích khác."
    );
    let text = Problem::NotEnoughSpace {
        need: 1_610_612_736,
        free: 0,
    }
    .to_string();
    assert_eq!(text, "Ổ đích không đủ chỗ: cần 1,5 GB, còn trống 0 B.");
}

#[test]
fn size_boundaries_roundtrip() {
    let t = T::new();
    for size in [MB - 1, MB, MEDIUM_LIMIT as usize - 1, MEDIUM_LIMIT as usize] {
        fs::write(t.src().join(format!("{size}.bin")), vec![7u8; size]).unwrap();
    }
    let r = t.run();
    assert_eq!(
        (r.status.clone(), r.copied, r.errors.len()),
        (Status::Done, 4, 0)
    );
    assert_same_tree(&t.src(), &t.dst().join("Nguồn"));
}
