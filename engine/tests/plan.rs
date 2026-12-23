use engine::{
    plan::{check, crosses_volume, plan, preview},
    scan::{is_system_dir, rel_base, scan},
    types::*,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, SystemTime},
};

static NEVER: AtomicBool = AtomicBool::new(false);

struct T {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn setup() -> T {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    fs::create_dir(root.join("dst")).unwrap();
    T { _dir: dir, root }
}

impl T {
    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let p = self.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
        p
    }
    fn dst(&self) -> PathBuf {
        self.root.join("dst")
    }
    fn plan(&self, sources: &[&str], policy: ConflictPolicy) -> Plan {
        let s: Vec<_> = sources.iter().map(|s| self.root.join(s)).collect();
        plan(scan(&s, &NEVER), &self.dst(), policy, &NEVER)
    }
}

fn set_mtime(p: &Path, t: SystemTime) {
    fs::OpenOptions::new()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn names(p: &Plan) -> Vec<String> {
    p.copies
        .iter()
        .map(|c| c.dst.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

fn disk(free: u64, fs: &str) -> DiskInfo {
    DiskInfo {
        disks: vec![0],
        kind: DriveKind::Ssd,
        removable: false,
        remote: false,
        fs: fs.into(),
        label: String::new(),
        free,
        total: free,
    }
}

fn copy_of(size: u64, dst: PathBuf, replace: bool) -> PlannedCopy {
    let item = Item {
        src: "x".into(),
        rel: "x".into(),
        size,
        created: 0,
        modified: 0,
        attrs: 0,
    };
    PlannedCopy { item, dst, replace }
}

#[test]
fn folder_source_keeps_its_name() {
    let t = setup();
    t.write(r"Anh\a.txt", "1");
    let s = scan(&[t.root.join("Anh")], &NEVER);
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.files[0].rel, Path::new(r"Anh\a.txt"));
}

#[test]
fn root_like_source_has_no_prefix() {
    assert_eq!(rel_base(Path::new(r"H:\")), Path::new(""));
    assert_eq!(rel_base(Path::new(r"H:\Anh")), Path::new("Anh"));
}

#[test]
fn system_folders_at_root_are_ignored() {
    for n in ["System Volume Information", "$RECYCLE.BIN", "$Recycle.Bin"] {
        assert!(is_system_dir(n.as_ref()), "{n}");
    }
    assert!(!is_system_dir("Anh".as_ref()));
}

#[test]
fn links_and_fcpart_are_ignored_and_listed() {
    let t = setup();
    t.write(r"src\a.txt", "1");
    t.write(r"src\x.fcpart", "do");
    t.write(r"khac\b.txt", "2");
    let ok = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(t.root.join(r"src\noi"))
        .arg(t.root.join("khac"))
        .output()
        .unwrap();
    assert!(ok.status.success());
    let s = scan(&[t.root.join("src")], &NEVER);
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.ignored.len(), 2);
    assert!(s.ignored.iter().any(|p| p.ends_with("noi")));
    assert!(s.ignored.iter().any(|p| p.ends_with("x.fcpart")));
}

#[test]
fn empty_dirs_are_kept() {
    let t = setup();
    fs::create_dir_all(t.root.join(r"src\rong\sau")).unwrap();
    let p = t.plan(&["src"], ConflictPolicy::KeepBoth);
    let deep = t.dst().join(r"src\rong\sau");
    assert!(p.dirs.iter().any(|d| d.dst == deep));
}

#[test]
fn identical_is_skipped() {
    let t = setup();
    let now = SystemTime::now();
    set_mtime(&t.write("x.jpg", "abc"), now);
    let old = t.write(r"dst\x.jpg", "abc");

    set_mtime(&old, now - Duration::from_secs(2));
    let p = t.plan(&["x.jpg"], ConflictPolicy::KeepBoth);
    assert_eq!((p.identical, p.copies.len(), p.conflicts), (1, 0, 0));

    set_mtime(&old, now - Duration::from_secs(3));
    let p = t.plan(&["x.jpg"], ConflictPolicy::KeepBoth);
    assert_eq!((p.identical, p.conflicts), (0, 1));
}

#[test]
fn conflict_policies() {
    let t = setup();
    t.write("x.jpg", "moi hon");
    let old = t.write(r"dst\x.jpg", "cu");

    let p = t.plan(&["x.jpg"], ConflictPolicy::Overwrite);
    assert!(p.copies[0].replace);
    assert_eq!(p.copies[0].dst, old);

    let p = t.plan(&["x.jpg"], ConflictPolicy::KeepBoth);
    assert!(!p.copies[0].replace);
    assert_eq!(names(&p), ["x (2).jpg"]);

    let p = t.plan(&["x.jpg"], ConflictPolicy::Skip);
    assert_eq!(
        (p.copies.len(), p.conflicts, p.skipped_conflicts),
        (0, 1, 1)
    );
}

#[test]
fn keep_both_is_idempotent() {
    let t = setup();
    let now = SystemTime::now();
    set_mtime(&t.write("x.jpg", "moi hon"), now);
    t.write(r"dst\x.jpg", "cu");
    set_mtime(&t.write(r"dst\x (2).jpg", "moi hon"), now);
    let p = t.plan(&["x.jpg"], ConflictPolicy::KeepBoth);
    assert_eq!((p.identical, p.copies.len(), p.conflicts), (1, 0, 0));
}

#[test]
fn same_name_from_two_sources_never_collides() {
    let t = setup();
    t.write(r"A\x.jpg", "mot");
    t.write(r"B\X.JPG", "hai!");
    let p = t.plan(&[r"A\x.jpg", r"B\X.JPG"], ConflictPolicy::Overwrite);
    assert_eq!(names(&p), ["x.jpg", "X (2).JPG"]);
    assert!(p.copies.iter().all(|c| !c.replace));
}

#[test]
fn folder_in_place_of_file_is_error() {
    let t = setup();
    t.write("x.jpg", "1");
    fs::create_dir(t.dst().join("x.jpg")).unwrap();
    let p = t.plan(&["x.jpg"], ConflictPolicy::Overwrite);
    assert_eq!((p.copies.len(), p.errors.len()), (0, 1));
}

#[test]
fn check_blocks() {
    let t = setup();
    t.write(r"src\a.txt", "1234");
    fs::create_dir_all(t.root.join(r"src\con")).unwrap();
    fs::create_dir_all(t.root.join("src2")).unwrap();
    let src = [t.root.join("src")];
    let ntfs = disk(1000, "NTFS");
    let p = plan(
        scan(&src, &NEVER),
        &t.dst(),
        ConflictPolicy::KeepBoth,
        &NEVER,
    );

    assert_eq!(check(&src, &t.dst(), &p, &ntfs), None);
    assert_eq!(check(&[], &t.dst(), &p, &ntfs), Some(Problem::NoSource));
    let inside = |d: &str| check(&src, &t.root.join(d), &p, &ntfs);
    assert_eq!(inside("src"), Some(Problem::DestInsideSource));
    assert_eq!(inside(r"SRC\con\chua co"), Some(Problem::DestInsideSource));
    assert_eq!(inside("src2"), None);
    assert_eq!(check(&src, &t.root, &p, &ntfs), Some(Problem::SameFolder));

    let net = DiskInfo {
        remote: true,
        ..ntfs.clone()
    };
    assert_eq!(check(&src, &t.dst(), &p, &net), Some(Problem::NetworkDrive));
    assert_eq!(
        check(&src, &t.dst(), &p, &disk(3, "NTFS")),
        Some(Problem::NotEnoughSpace { need: 4, free: 3 })
    );

    let big = |size| Plan {
        copies: vec![copy_of(size, "d".into(), false)],
        ..Default::default()
    };
    let fat = disk(u64::MAX, "FAT32");
    assert!(matches!(
        check(&src, &t.dst(), &big(4_294_967_296), &fat),
        Some(Problem::TooBigForFat32 { .. })
    ));
    assert_eq!(check(&src, &t.dst(), &big(4_294_967_295), &fat), None);
}

#[test]
fn overwrite_space_counts_old_file() {
    let t = setup();
    t.write(r"src\a.txt", "1");
    let old = "x".repeat(80);
    let (a, b) = (t.write(r"dst\a", &old), t.write(r"dst\b", &old));
    let p = Plan {
        copies: vec![copy_of(90, a, true), copy_of(90, b, true)],
        ..Default::default()
    };
    let src = [t.root.join("src")];
    assert_eq!(check(&src, &t.dst(), &p, &disk(100, "NTFS")), None);
    assert_eq!(
        check(&src, &t.dst(), &p, &disk(99, "NTFS")),
        Some(Problem::NotEnoughSpace {
            need: 100,
            free: 99
        })
    );
}

#[test]
#[ignore = "cần quyền tạo symlink: bật Developer Mode rồi chạy với --ignored"]
fn file_link_in_destination_is_not_identical() {
    let t = setup();
    let src = t.write("x.jpg", "abc");
    std::os::windows::fs::symlink_file(&src, t.dst().join("x.jpg")).unwrap();
    let p = t.plan(&["x.jpg"], ConflictPolicy::KeepBoth);
    assert_eq!((p.identical, p.copies.len()), (0, 1));
}

#[test]
fn numbering_a_long_name_stays_within_the_limit() {
    let t = setup();
    // Chữ có dấu và emoji: giới hạn tính theo đơn vị UTF-16, không theo byte hay ký tự.
    for stem in [
        "n".repeat(251),
        "ế".repeat(251),
        format!("x{}", "😀".repeat(125)),
    ] {
        let name = format!("{stem}.txt");
        let now = SystemTime::now();
        set_mtime(&t.write(&name, "moi hon"), now);
        let old = t.write(&format!(r"dst\{name}"), "cu");
        let p = t.plan(&[&name], ConflictPolicy::KeepBoth);
        let got = &names(&p)[0];
        assert!(
            got.encode_utf16().count() <= 255,
            "{}",
            got.encode_utf16().count()
        );
        assert!(
            got.ends_with(" (2).txt") && !got.contains('\u{FFFD}'),
            "{got}"
        );
        // Chạy lại phải nhận ra bản đã đánh số.
        fs::copy(t.root.join(&name), t.dst().join(got)).unwrap();
        set_mtime(&t.dst().join(got), now);
        assert_eq!(t.plan(&[&name], ConflictPolicy::KeepBoth).identical, 1);
        fs::remove_file(old).unwrap();
    }
}

#[test]
fn destination_folder_on_another_volume_is_noticed() {
    let t = setup();
    t.write(r"src\a.txt", "1");
    let p = t.plan(&["src"], ConflictPolicy::KeepBoth);
    assert!(!crosses_volume(&p, &t.dst()));

    // Chỉ trỏ tới gốc một ổ khác để đọc, không ghi gì vào đó.
    let own = t.root.to_string_lossy().chars().next().unwrap();
    let other = ('A'..='Z')
        .filter(|c| !c.eq_ignore_ascii_case(&own))
        .map(|c| format!("{c}:\\"))
        .find(|r| Path::new(r).exists());
    let Some(other) = other else {
        eprintln!("BỎ QUA: máy chỉ có một ổ");
        return;
    };
    let ok = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(t.dst().join("src"))
        .arg(other)
        .output()
        .unwrap();
    assert!(ok.status.success());
    let p = t.plan(&["src"], ConflictPolicy::KeepBoth);
    assert!(crosses_volume(&p, &t.dst()));
}

#[test]
fn low_space_still_lets_the_user_choose() {
    let t = setup();
    for i in 0..10 {
        t.write(&format!(r"src\{i}"), &"n".repeat(100));
        t.write(&format!(r"dst\src\{i}"), &"c".repeat(99));
    }
    let src = [t.root.join("src")];
    let small = disk(150, "NTFS");
    let both = t.plan(&["src"], ConflictPolicy::KeepBoth);
    let problem = check(&src, &t.dst(), &both, &small);
    assert!(matches!(problem, Some(Problem::NotEnoughSpace { .. })));
    // Ghi đè vẫn đủ chỗ, nên bản xem trước phải để người dùng tới được câu hỏi.
    let shown = preview(&both, problem);
    assert_eq!((shown.problem, shown.conflicts), (None, 10));
    let over = t.plan(&["src"], ConflictPolicy::Overwrite);
    assert_eq!(check(&src, &t.dst(), &over, &small), None);

    // Lý do khác, hoặc không có gì trùng để chọn, thì vẫn chặn.
    assert!(
        preview(&both, Some(Problem::DestInsideSource))
            .problem
            .is_some()
    );
    let none = plan(
        Default::default(),
        &t.dst(),
        ConflictPolicy::KeepBoth,
        &NEVER,
    );
    let problem = Problem::NotEnoughSpace { need: 2, free: 1 };
    assert!(preview(&none, Some(problem)).problem.is_some());
}

#[test]
fn file_in_place_of_a_folder_is_one_clear_error() {
    let t = setup();
    t.write(r"src\2024\a.txt", "a");
    t.write(r"src\2024\sau\b.txt", "b");
    t.write(r"src\c.txt", "c");
    t.write(r"dst\src\2024", "file co san");
    let p = t.plan(&["src"], ConflictPolicy::KeepBoth);
    assert_eq!(names(&p), ["c.txt"]);
    assert_eq!(p.errors.len(), 1);
    assert!(
        p.errors[0].path.ends_with(r"dst\src\2024"),
        "{:?}",
        p.errors
    );
    assert!(p.errors[0].message.contains("file trùng tên với thư mục"));
}

#[test]
fn file_and_folder_of_the_same_name_both_arrive() {
    let t = setup();
    t.write(r"x\Anh\a.txt", "a");
    t.write(r"y\Anh", "file");
    let p = t.plan(&[r"x\Anh", r"y\Anh"], ConflictPolicy::KeepBoth);
    let mut got = names(&p);
    got.sort();
    assert_eq!(got, ["Anh (2)", "a.txt"]);
}

#[test]
fn dates_before_1980_are_recognised_on_fat() {
    // FAT không lưu được ngày trước 1980 nên bản ở đích mang ngày sớm nhất có thể.
    let t = setup();
    let day = |d: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(d * 86400);
    let src = t.write("a.txt", "x");
    let dst = t.write(r"dst\a.txt", "x");
    set_mtime(&src, day(0));
    set_mtime(&dst, day(3653));
    assert_eq!(t.plan(&["a.txt"], ConflictPolicy::KeepBoth).identical, 1);
    set_mtime(&dst, day(3000));
    assert_eq!(t.plan(&["a.txt"], ConflictPolicy::KeepBoth).identical, 0);
}
