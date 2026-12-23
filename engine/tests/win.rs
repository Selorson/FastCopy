use engine::win::{self, ALIGN, AlignedBuf, RawFile};
use std::{fs, io, os::windows::fs::OpenOptionsExt};

const MB: usize = 1 << 20;

fn set_readonly(p: &std::path::Path, on: bool) {
    let mut perm = fs::metadata(p).unwrap().permissions();
    perm.set_readonly(on);
    fs::set_permissions(p, perm).unwrap();
}

#[test]
fn unbuffered_odd_size_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.bin");
    let size = MB + 777;
    let mut buf = AlignedBuf::new(MB + ALIGN).unwrap();
    for (i, b) in buf.iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }
    let f = RawFile::create(&p, true).unwrap();
    f.preallocate(size as u64).unwrap();
    f.write_all(&buf).unwrap();
    f.set_len(size as u64).unwrap();
    f.flush().unwrap();
    drop(f);

    assert_eq!(fs::metadata(&p).unwrap().len(), 1_049_353);
    assert_eq!(fs::read(&p).unwrap(), &buf[..size]);

    let f = RawFile::open_read(&p, true).unwrap();
    let mut back = AlignedBuf::new(MB + ALIGN).unwrap();
    assert_eq!(f.read(&mut back).unwrap(), size);
    assert_eq!(&back[..size], &buf[..size]);
}

#[test]
fn preallocate_keeps_visible_size_zero() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.bin");
    let f = RawFile::create(&p, true).unwrap();
    f.preallocate(MB as u64).unwrap();
    assert_eq!(fs::metadata(&p).unwrap().len(), 0);
}

#[test]
fn publish_without_replace_keeps_existing() {
    let dir = tempfile::tempdir().unwrap();
    let (tmp, dst) = (dir.path().join("t"), dir.path().join("d"));
    fs::write(&tmp, "moi").unwrap();
    fs::write(&dst, "cu").unwrap();
    assert!(win::publish(&tmp, &dst, false, false).is_err());
    assert_eq!(fs::read(&dst).unwrap(), b"cu");
    assert_eq!(fs::read(&tmp).unwrap(), b"moi");
}

#[test]
fn publish_replaces_readonly() {
    let dir = tempfile::tempdir().unwrap();
    let (tmp, dst) = (dir.path().join("t"), dir.path().join("d"));
    fs::write(&tmp, "moi").unwrap();
    fs::write(&dst, "cu").unwrap();
    set_readonly(&dst, true);
    win::publish(&tmp, &dst, true, true).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"moi");
    assert!(!tmp.exists());
}

#[test]
fn publish_failure_restores_readonly() {
    let dir = tempfile::tempdir().unwrap();
    let (tmp, dst) = (dir.path().join("t"), dir.path().join("d"));
    fs::write(&tmp, "moi").unwrap();
    fs::write(&dst, "cu").unwrap();
    set_readonly(&dst, true);
    // share_mode(1): chỉ cho đọc, không cho xoá/đổi tên
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&dst)
        .unwrap();
    assert!(win::publish(&tmp, &dst, true, false).is_err());
    drop(held);
    assert_eq!(fs::read(&dst).unwrap(), b"cu");
    assert!(fs::metadata(&dst).unwrap().permissions().readonly());
    set_readonly(&dst, false);
}

#[test]
fn disk_info_of_missing_child_uses_parent() {
    let dir = tempfile::tempdir().unwrap();
    let info = win::disk_info(&dir.path().join("chua").join("co")).unwrap();
    assert!(info.total > 0 && info.free > 0);
    assert!(!info.disks.is_empty());
    assert!(!info.fs.is_empty());
    assert!(!info.remote);
}

#[test]
fn fatal_codes() {
    for c in [21, 39, 55, 112, 433, 1167] {
        assert!(win::is_fatal(&io::Error::from_raw_os_error(c)), "{c}");
    }
    for c in [5, 32] {
        assert!(!win::is_fatal(&io::Error::from_raw_os_error(c)), "{c}");
    }
}

#[test]
fn sync_volume_leaves_nothing_and_reports_missing_drive() {
    let dir = tempfile::tempdir().unwrap();
    win::sync_volume(dir.path()).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(win::sync_volume(&dir.path().join("khong co")).is_err());
}

#[test]
fn verbatim_accepts_any_text() {
    // Ký tự có dấu nằm vắt qua byte thứ ba.
    for p in ["đồ án", "aế", r"\\ổ-cứng\chung", "", "a"] {
        let _ = win::verbatim(p.as_ref());
    }
    let share = win::verbatim(r"\\ổ-cứng\chung".as_ref()).unwrap();
    assert_eq!(share.to_str().unwrap(), r"\\?\UNC\ổ-cứng\chung");
}
