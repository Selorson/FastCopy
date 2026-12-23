use engine::{
    copy_file::Transfer,
    job::{MEDIUM_LIMIT, prepare, run, strategy},
    types::*,
};
use std::{
    fs,
    os::windows::fs::{FileTimesExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::{Duration, Instant, SystemTime},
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

fn put(p: PathBuf, content: &str) -> PathBuf {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, content).unwrap();
    p
}

fn junction(link: &Path, target: &Path) {
    let ok = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(ok.status.success());
}

fn go(sources: &[PathBuf], dst: &Path, conflict: ConflictPolicy) -> Report {
    let opt = Options {
        verify: true,
        conflict,
    };
    run(sources, dst, &opt, &AtomicBool::new(false), &|_| {})
}

fn assert_refused(r: &Report) {
    let Status::Stopped { reason } = &r.status else {
        panic!("phải bị chặn: {r:?}")
    };
    assert!(reason.contains("ghi vào chính nguồn"), "{reason}");
    assert_eq!((r.copied, r.identical), (0, 0));
}

#[test]
fn never_writes_into_source_with_same_nested_name() {
    for policy in [ConflictPolicy::Overwrite, ConflictPolicy::KeepBoth] {
        let t = T::new();
        let root = t.dir.path().join("T");
        let photo = put(root.join(r"Anh\Anh\a.jpg"), "bức ảnh duy nhất");
        put(root.join(r"Anh\Anh\Anh\a.jpg"), "khác");
        assert_refused(&go(&[root.join(r"Anh\Anh")], &root, policy));
        assert_eq!(fs::read_to_string(photo).unwrap(), "bức ảnh duy nhất");
        assert_eq!(files(&root).len(), 2);
    }
}

#[test]
fn never_writes_into_another_source() {
    let t = T::new();
    let (usb, bk) = (t.dir.path().join("usb"), t.dir.path().join("bk"));
    put(usb.join(r"Anh\sub\a.jpg"), "từ usb");
    let folder = put(bk.join(r"Anh\sub\a.jpg"), "bản gốc");
    let sources = [usb.join("Anh"), bk.join(r"Anh\sub")];
    assert_refused(&go(&sources, &bk, ConflictPolicy::Overwrite));
    // Nguồn thứ hai là một file lẻ.
    let sources = [usb.join("Anh"), folder.clone()];
    assert_refused(&go(&sources, &bk, ConflictPolicy::Overwrite));
    assert_eq!(fs::read_to_string(folder).unwrap(), "bản gốc");
}

#[test]
fn link_back_to_source_is_not_a_backup() {
    let t = T::new();
    put(t.src().join("a.jpg"), "1");
    fs::create_dir(t.dst()).unwrap();
    junction(&t.dst().join("Nguồn"), &t.src());
    assert_refused(&t.run());
}

#[test]
fn sibling_under_destination_is_still_allowed() {
    let t = T::new();
    let root = t.dir.path().join("T");
    put(root.join(r"Anh\Anh\a.jpg"), "1");
    let r = go(&[root.join(r"Anh\Anh")], &root, ConflictPolicy::KeepBoth);
    assert_eq!((r.status, r.copied, r.errors.len()), (Status::Done, 1, 0));
    assert!(root.join(r"Anh\a.jpg").exists());
}

#[test]
fn picked_link_is_an_error_not_a_success() {
    let t = T::new();
    put(t.src().join("a.jpg"), "1");
    let link = t.dir.path().join("lối tắt");
    junction(&link, &t.src());
    assert_eq!(prepare(std::slice::from_ref(&link), &t.dst()).errors, 1);
    let r = go(&[link], &t.dst(), ConflictPolicy::KeepBoth);
    assert_eq!((r.copied, r.errors.len()), (0, 1));
    assert!(r.errors[0].message.contains("lối tắt"), "{r:?}");
}

#[test]
fn works_where_only_folders_may_be_created() {
    let t = T::new();
    put(t.src().join("a.jpg"), "1");
    fs::create_dir(t.dst()).unwrap();
    // Giống gốc ổ C: với người dùng thường: tạo được thư mục, không tạo được file.
    let ok = std::process::Command::new("icacls")
        .arg(t.dst())
        .args(["/deny", "*S-1-1-0:(WD)"])
        .output()
        .unwrap();
    assert!(ok.status.success());
    let r = t.run();
    assert_eq!((r.status, r.copied, r.errors.len()), (Status::Done, 1, 0));
}

#[test]
fn trailing_dot_and_space_survive() {
    let t = T::new();
    let raw = |p: PathBuf| PathBuf::from(format!(r"\\?\{}", p.display()));
    fs::create_dir(t.src().join("a")).unwrap();
    for name in [r"a.\lost.txt", r"Anh \x.txt", "tail.", "cách "] {
        put(raw(t.src()).join(name), name);
    }
    let r = t.run();
    assert_eq!((r.status, r.copied, r.errors.len()), (Status::Done, 4, 0));
    for name in [r"a.\lost.txt", r"Anh \x.txt", "tail.", "cách "] {
        let copied = fs::read_to_string(raw(t.dst()).join("Nguồn").join(name));
        assert_eq!(copied.unwrap(), name);
    }
    // Chính thư mục được chọn có dấu cách ở cuối tên.
    let picked = t.src().join("Anh ");
    let r = go(&[picked], &t.dst(), ConflictPolicy::KeepBoth);
    assert_eq!((r.copied, r.errors.len()), (1, 0), "{:?}", r.errors);
}

#[test]
fn messages_show_plain_paths_and_plain_words() {
    let t = T::new();
    let locked = put(t.src().join("a.txt"), "1");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let r = t.run();
    drop(held);
    assert_eq!(r.errors[0].path, locked.display().to_string());

    let free = ('A'..='Z')
        .rev()
        .find(|c| !Path::new(&format!("{c}:\\")).exists())
        .unwrap();
    let gone = prepare(&[t.src()], Path::new(&format!("{free}:\\Backup")));
    assert_eq!(gone.problem.unwrap(), "Ổ đĩa đã bị ngắt kết nối.");
    let taken = std::io::Error::from_raw_os_error(183);
    assert_eq!(
        engine::message(&taken),
        "Ở đích vừa có file trùng tên. Hãy chạy lại."
    );
}

#[test]
fn cancel_while_scanning_writes_nothing() {
    let t = T::tree();
    let opt = Options {
        verify: true,
        conflict: ConflictPolicy::KeepBoth,
    };
    let r = run(&[t.src()], &t.dst(), &opt, &AtomicBool::new(true), &|_| {});
    assert_eq!(
        (r.status, r.copied, r.errors.len()),
        (Status::Cancelled, 0, 0)
    );
    assert!(!t.dst().exists());
}

#[test]
fn error_names_the_side_that_failed() {
    let t = T::new();
    put(t.src().join("a.txt"), "bản mới");
    let old = put(t.dst().join("Nguồn").join("a.txt"), "bản cũ");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&old)
        .unwrap();
    let r = go(&[t.src()], &t.dst(), ConflictPolicy::Overwrite);
    drop(held);
    assert_eq!((r.copied, r.errors.len()), (0, 1));
    assert_eq!(r.errors[0].path, old.display().to_string());
    assert!(r.errors[0].message.contains("chương trình khác"), "{r:?}");
    assert_eq!(fs::read_to_string(old).unwrap(), "bản cũ");
}

#[test]
fn folders_keep_their_times() {
    let t = T::new();
    put(t.src().join("nho").join("a.txt"), "1");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    let set = |p: &Path, times: fs::FileTimes| {
        fs::OpenOptions::new()
            .access_mode(0x100)
            .custom_flags(0x0200_0000)
            .open(p)
            .unwrap()
            .set_times(times)
            .unwrap();
    };
    let both = fs::FileTimes::new().set_modified(old).set_created(old);
    for d in ["nho", "rong", ""] {
        set(&t.src().join(d), both);
    }
    // Thư mục đã có sẵn ở đích: không đổi ngày tạo của nó.
    let existing = t.dst().join("Nguồn").join("rong");
    fs::create_dir_all(&existing).unwrap();
    let born = fs::metadata(&existing).unwrap().created().unwrap();

    assert_eq!(t.run().status, Status::Done);
    for d in ["nho", "rong", ""] {
        let m = fs::metadata(t.dst().join("Nguồn").join(d)).unwrap();
        assert_eq!(m.modified().unwrap(), old, "{d}");
    }
    let new = fs::metadata(t.dst().join("Nguồn").join("nho")).unwrap();
    assert_eq!(new.created().unwrap(), old);
    assert_eq!(fs::metadata(&existing).unwrap().created().unwrap(), born);
}

#[test]
fn works_through_a_subst_drive() {
    struct Subst(String);
    impl Drop for Subst {
        fn drop(&mut self) {
            let _ = std::process::Command::new("subst")
                .args([&self.0, "/D"])
                .status();
        }
    }
    let t = T::new();
    put(t.src().join("a.txt"), "1");
    fs::create_dir(t.dst()).unwrap();
    let free = ('A'..='Z')
        .rev()
        .skip(3)
        .find(|c| !Path::new(&format!("{c}:\\")).exists());
    let drive = Subst(format!("{}:", free.unwrap()));
    let ok = std::process::Command::new("subst")
        .arg(&drive.0)
        .arg(t.dir.path())
        .status()
        .unwrap();
    assert!(ok.success());
    let root = PathBuf::from(format!("{}\\", drive.0));
    let r = go(
        &[root.join("Nguồn")],
        &root.join("dich"),
        ConflictPolicy::KeepBoth,
    );
    assert_eq!((r.status, r.copied, r.errors.len()), (Status::Done, 1, 0));
    assert_eq!(
        fs::read_to_string(t.dst().join("Nguồn").join("a.txt")).unwrap(),
        "1"
    );

    // Chọn cả ổ rồi chọn thêm một thư mục trong ổ đó: mỗi file chỉ chép một lần.
    let other = tempfile::tempdir().unwrap();
    let both = [root.clone(), root.join("Nguồn")];
    let r = go(&both, other.path(), ConflictPolicy::KeepBoth);
    assert_eq!((r.status, r.copied, r.errors.len()), (Status::Done, 2, 0));
    assert!(!other.path().join("Nguồn").join("a (2).txt").exists());
}

#[test]
fn unknown_errors_have_no_bare_code() {
    // 1314 không có câu riêng: vẫn phải là câu đọc được, không kèm "(os error N)".
    for code in [123, 225, 1314] {
        let text = engine::message(&std::io::Error::from_raw_os_error(code));
        assert!(
            !text.contains("os error") && !text.contains(&code.to_string()),
            "{text}"
        );
    }
}

#[test]
fn overwrite_only_touches_what_was_asked_about() {
    // Hai thẻ nhớ trùng tên ảnh; lần đầu người dùng đã chọn giữ cả hai.
    let t = T::new();
    let (one, two) = (t.dir.path().join("1/DCIM"), t.dir.path().join("2/DCIM"));
    for i in 0..5 {
        put(one.join(format!("{i}.jpg")), &format!("thẻ 1 ảnh {i}"));
        put(
            two.join(format!("{i}.jpg")),
            &format!("thẻ HAI, ảnh số {i}"),
        );
    }
    go(&[one], &t.dst(), ConflictPolicy::KeepBoth);
    go(
        std::slice::from_ref(&two),
        &t.dst(),
        ConflictPolicy::KeepBoth,
    );

    put(t.dst().join("DCIM/ghi chú.txt"), "cũ");
    put(two.join("ghi chú.txt"), "mới hơn");
    assert_eq!(
        engine::job::prepare(std::slice::from_ref(&two), &t.dst()).conflicts,
        1
    );
    let r = go(&[two], &t.dst(), ConflictPolicy::Overwrite);
    assert_eq!((r.copied, r.identical), (1, 5));
    for i in 0..5 {
        let kept = fs::read_to_string(t.dst().join(format!("DCIM/{i}.jpg"))).unwrap();
        assert_eq!(kept, format!("thẻ 1 ảnh {i}"));
    }
}

#[test]
fn two_jobs_never_share_a_destination() {
    let t = T::tree();
    let inside = t.dst().join("Nguồn");
    let elsewhere = tempfile::tempdir().unwrap();
    let seen = std::sync::Mutex::new(None);
    let r = run(
        &[t.src()],
        &t.dst(),
        &VERIFIED,
        &AtomicBool::new(false),
        &|_| {
            let mut seen = seen.lock().unwrap();
            if seen.is_none() {
                *seen = Some(
                    [&t.dst(), &inside, elsewhere.path()]
                        .map(|d: &Path| go(&[t.src()], d, ConflictPolicy::KeepBoth).status),
                );
            }
        },
    );
    assert_eq!(r.status, Status::Done);
    let [same, nested, other] = seen.into_inner().unwrap().unwrap();
    for s in [same, nested] {
        assert!(
            matches!(&s, Status::Stopped { reason } if reason.contains("FastCopy khác")),
            "{s:?}"
        );
    }
    assert_eq!(other, Status::Done);
    // Xong thì khoá phải nhả.
    assert_eq!(t.run().status, Status::Done);
}
