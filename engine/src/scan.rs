//! Quét nguồn. Không ghi gì.

use crate::types::{FileError, Item, Scan};
use std::{
    ffi::OsStr,
    fs::{self, FileType, Metadata},
    io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

/// Đuôi của file đang chép dở.
pub const PART_EXT: &str = "fcpart";

/// Phần đường dẫn giữ lại ở đích: thư mục giữ tên của nó, còn cả ổ thì đổ thẳng vào đích.
pub fn rel_base(source: &Path) -> PathBuf {
    source.file_name().map(PathBuf::from).unwrap_or_default()
}

pub fn is_system_dir(name: &OsStr) -> bool {
    ["System Volume Information", "$RECYCLE.BIN"]
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}

fn is_part(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(PART_EXT))
}

impl Scan {
    fn fail(&mut self, p: &Path, e: &io::Error) {
        self.errors.push(FileError {
            path: crate::show(p),
            message: crate::message(e),
        });
    }

    fn add(&mut self, src: PathBuf, rel: PathBuf, kind: FileType, meta: io::Result<Metadata>) {
        // is_symlink gồm cả junction; file OneDrive chưa tải về không phải link nên vẫn được chép.
        if kind.is_symlink() || (kind.is_file() && is_part(&src)) {
            self.ignored.push(crate::show(&src));
            return;
        }
        match meta {
            Ok(m) => self.files.push(Item {
                src,
                rel,
                size: m.len(),
                created: m.creation_time(),
                modified: m.last_write_time(),
                attrs: m.file_attributes(),
            }),
            Err(e) => self.fail(&src, &e),
        }
    }

    fn walk(&mut self, source: &Path, base: PathBuf, cancel: &AtomicBool) {
        let at_root = base.as_os_str().is_empty();
        let mut stack = vec![(source.to_path_buf(), base)];
        while let Some((dir, rel)) = stack.pop() {
            if cancel.load(Relaxed) {
                return;
            }
            let entries = match fs::read_dir(&dir) {
                Ok(e) => e,
                Err(e) => {
                    self.fail(&dir, &e);
                    continue;
                }
            };
            if !rel.as_os_str().is_empty() {
                self.dirs.push((dir.clone(), rel.clone()));
            }
            for entry in entries {
                let (entry, kind) = match entry.and_then(|e| e.file_type().map(|k| (e, k))) {
                    Ok(x) => x,
                    Err(e) => {
                        self.fail(&dir, &e);
                        continue;
                    }
                };
                let name = entry.file_name();
                if kind.is_dir() {
                    if !(at_root && dir == source && is_system_dir(&name)) {
                        stack.push((entry.path(), rel.join(&name)));
                    }
                } else {
                    self.add(entry.path(), rel.join(&name), kind, entry.metadata());
                }
            }
        }
    }
}

/// Bị huỷ thì trả về phần đã quét; nơi gọi phải tự xem `cancel`.
pub fn scan(sources: &[PathBuf], cancel: &AtomicBool) -> Scan {
    let mut out = Scan::default();
    let whole_drives: Vec<_> = sources.iter().filter(|s| s.file_name().is_none()).collect();
    for source in sources {
        // Đã chọn cả ổ thì mục nằm ngay trong ổ đó đã có phần, chép nữa sẽ thành bản " (2)".
        let covered = whole_drives.iter().any(|d| source.parent() == Some(d));
        if covered && !source.file_name().is_some_and(is_system_dir) {
            continue;
        }
        match fs::symlink_metadata(source) {
            Ok(m) if m.is_dir() => out.walk(source, rel_base(source), cancel),
            Ok(m) if m.is_symlink() => out.errors.push(FileError {
                path: crate::show(source),
                message:
                    "Đây là lối tắt (link) tới nơi khác. Hãy chọn chính thư mục hoặc file gốc."
                        .into(),
            }),
            Ok(m) => out.add(source.clone(), rel_base(source), m.file_type(), Ok(m)),
            Err(e) => out.fail(source, &e),
        }
    }
    out
}
