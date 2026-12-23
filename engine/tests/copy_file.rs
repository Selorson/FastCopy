use engine::{
    copy_file::{CopyError, Ctx, Stage, Transfer, copy_one, pads_past_fat32, temp_path},
    types::*,
};
use std::{
    fs,
    io::{Seek, SeekFrom, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::SeqCst},
};

const MB: usize = 1 << 20;
const ALL: [Transfer; 3] = [Transfer::Small, Transfer::Parallel, Transfer::Alternate];
type Hook<'a> = &'a (dyn Fn(Stage, &Path) + Sync);

struct T {
    dir: tempfile::TempDir,
    data: Vec<u8>,
    p: PlannedCopy,
}

fn setup(size: usize) -> T {
    setup_named(size, "a.bin")
}

fn setup_named(size: usize, name: &str) -> T {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src").join(name);
    let dst = dir.path().join("dst").join(name);
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::create_dir(dir.path().join("dst")).unwrap();
    let data: Vec<u8> = (0..size).map(|i| (i * 31 + i / 4096) as u8).collect();
    fs::write(&src, &data).unwrap();
    let m = fs::metadata(&src).unwrap();
    let item = Item {
        src,
        rel: name.into(),
        size: size as u64,
        created: m.creation_time(),
        modified: m.last_write_time(),
        attrs: m.file_attributes(),
    };
    T {
        dir,
        data,
        p: PlannedCopy {
            item,
            dst,
            replace: false,
        },
    }
}

impl T {
    fn run(&self, t: Transfer, hook: Option<Hook>) -> Result<(), CopyError> {
        self.run_full(t, true, &AtomicBool::new(false), hook).0
    }

    fn run_full(
        &self,
        t: Transfer,
        verify: bool,
        cancel: &AtomicBool,
        hook: Option<Hook>,
    ) -> (Result<(), CopyError>, i64) {
        let done = AtomicI64::new(0);
        let work = |n: i64| {
            done.fetch_add(n, SeqCst);
        };
        let r = copy_one(
            &self.p,
            t,
            &Ctx {
                verify,
                durable_rename: false,
                cancel,
                work: &work,
                hook,
            },
        );
        (r, done.load(SeqCst))
    }

    fn dest_files(&self) -> Vec<PathBuf> {
        fs::read_dir(self.dir.path().join("dst"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect()
    }
}

fn flip_first_byte(p: &Path) {
    let old = fs::read(p).unwrap()[0];
    let mut f = fs::OpenOptions::new().write(true).open(p).unwrap();
    f.seek(SeekFrom::Start(0)).unwrap();
    f.write_all(&[!old]).unwrap();
}

#[test]
fn roundtrip_sizes() {
    for t in ALL {
        for size in [0, 1, 4095, 4096, 4097, MB, 40 * MB + 777] {
            let c = setup(size);
            let mut perm = fs::metadata(&c.p.item.src).unwrap().permissions();
            perm.set_readonly(true);
            fs::set_permissions(&c.p.item.src, perm.clone()).unwrap();

            c.run(t, None).unwrap();

            let (s, d) = (
                fs::metadata(&c.p.item.src).unwrap(),
                fs::metadata(&c.p.dst).unwrap(),
            );
            assert!(fs::read(&c.p.dst).unwrap() == c.data, "{t:?} {size}");
            assert_eq!(s.last_write_time(), d.last_write_time(), "{t:?} {size}");
            assert_eq!(s.creation_time(), d.creation_time(), "{t:?} {size}");
            assert!(d.permissions().readonly());
            assert_eq!(c.dest_files(), std::slice::from_ref(&c.p.dst));

            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            fs::set_permissions(&c.p.item.src, perm.clone()).unwrap();
            fs::set_permissions(&c.p.dst, perm).unwrap();
        }
    }
}

#[test]
fn corruption_is_retried_once() {
    for t in ALL {
        let c = setup(3 * MB + 5);
        let tries = AtomicU32::new(0);
        let hook = |s: Stage, p: &Path| {
            if s == Stage::AfterFlush && tries.fetch_add(1, SeqCst) == 0 {
                flip_first_byte(p);
            }
        };
        c.run(t, Some(&hook)).unwrap();
        assert_eq!(tries.load(SeqCst), 2);
        assert!(fs::read(&c.p.dst).unwrap() == c.data);
    }
}

#[test]
fn corruption_twice_fails() {
    for t in ALL {
        let c = setup(3 * MB + 5);
        let hook = |s: Stage, p: &Path| {
            if s == Stage::AfterFlush {
                flip_first_byte(p);
            }
        };
        assert!(matches!(
            c.run(t, Some(&hook)),
            Err(CopyError::VerifyFailed)
        ));
        assert!(c.dest_files().is_empty());
    }
}

#[test]
fn corruption_keeps_old_file() {
    let mut c = setup(5000);
    fs::write(&c.p.dst, "ban cu").unwrap();
    c.p.replace = true;
    let hook = |s: Stage, p: &Path| {
        if s == Stage::AfterFlush {
            flip_first_byte(p);
        }
    };
    assert!(c.run(Transfer::Parallel, Some(&hook)).is_err());
    assert_eq!(fs::read(&c.p.dst).unwrap(), b"ban cu");
    assert_eq!(c.dest_files().len(), 1);
}

#[test]
fn source_changed_detected() {
    for t in ALL {
        let c = setup(5000);
        let src = c.p.item.src.clone();
        let hook = |s: Stage, _: &Path| {
            if s == Stage::AfterRead {
                fs::OpenOptions::new()
                    .append(true)
                    .open(&src)
                    .unwrap()
                    .write_all(b"them")
                    .unwrap();
            }
        };
        assert!(matches!(
            c.run(t, Some(&hook)),
            Err(CopyError::SourceChanged)
        ));
        assert!(c.dest_files().is_empty());
    }
}

#[test]
fn cancel_cleans_temp() {
    for t in ALL {
        let c = setup(5000);
        let cancel = AtomicBool::new(false);
        let hook = |s: Stage, _: &Path| {
            if s == Stage::AfterRead {
                cancel.store(true, SeqCst);
            }
        };
        let (r, _) = c.run_full(t, true, &cancel, Some(&hook));
        assert!(matches!(r, Err(CopyError::Cancelled)));
        assert!(c.dest_files().is_empty());
    }
}

#[test]
fn work_adds_up() {
    let size = 3 * MB + 5;
    for t in ALL {
        let c = setup(size);
        let tries = AtomicU32::new(0);
        let hook = |s: Stage, p: &Path| {
            if s == Stage::AfterFlush && tries.fetch_add(1, SeqCst) == 0 {
                flip_first_byte(p);
            }
        };
        let (r, work) = c.run_full(t, true, &AtomicBool::new(false), Some(&hook));
        r.unwrap();
        assert_eq!(work, 2 * size as i64);

        let c = setup(size);
        let (r, work) = c.run_full(t, false, &AtomicBool::new(false), None);
        r.unwrap();
        assert_eq!(work, size as i64);
    }
}

#[test]
fn long_name_255() {
    let name = format!("{}.bin", "ả".repeat(251));
    assert_eq!(name.encode_utf16().count(), 255);
    let c = setup_named(5000, &name);
    assert!(
        temp_path(&c.p.dst)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .encode_utf16()
            .count()
            <= 255
    );
    c.run(Transfer::Parallel, None).unwrap();
    assert!(fs::read(&c.p.dst).unwrap() == c.data);
}

#[test]
fn long_path_and_vietnamese() {
    let mut c = setup(5000);
    let deep = c
        .dir
        .path()
        .join("dst")
        .join("d".repeat(120))
        .join("e".repeat(120));
    fs::create_dir_all(&deep).unwrap();
    c.p.dst = deep.join("Ảnh cưới Đà Nẵng.jpg");
    assert!(c.p.dst.as_os_str().len() > 260);
    c.run(Transfer::Alternate, None).unwrap();
    assert!(fs::read(&c.p.dst).unwrap() == c.data);
}

#[test]
fn readonly_leftover_temp_is_replaced() {
    let c = setup(5000);
    let tmp = temp_path(&c.p.dst);
    fs::write(&tmp, "do dang").unwrap();
    let mut perm = fs::metadata(&tmp).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&tmp, perm).unwrap();
    c.run(Transfer::Parallel, None).unwrap();
    assert_eq!(c.dest_files(), std::slice::from_ref(&c.p.dst));
}

#[test]
fn padding_never_crosses_the_fat32_limit() {
    const LIMIT: u64 = 1 << 32;
    for (size, expected) in [
        (1, false),
        (LIMIT - 4096, false),
        (LIMIT - 4095, true),
        (LIMIT - 1, true),
        (LIMIT, false),
        (LIMIT + 1, false),
    ] {
        assert_eq!(pads_past_fat32(size), expected, "{size}");
    }
}

#[test]
fn same_size_edit_during_copy_is_noticed() {
    for t in ALL {
        let c = setup(5000);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(100);
        let f = fs::File::options().write(true).open(&c.p.item.src).unwrap();
        f.set_modified(old).unwrap();
        drop(f);
        let edit = |s: Stage, _: &Path| {
            if s == Stage::AfterRead {
                fs::write(&c.p.item.src, "y".repeat(5000)).unwrap();
            }
        };
        let r = c.run(t, Some(&edit));
        assert!(matches!(r, Err(CopyError::SourceChanged)), "{t:?} {r:?}");
        assert!(c.dest_files().is_empty());
    }
}
