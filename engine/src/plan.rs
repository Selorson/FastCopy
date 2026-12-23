//! So nguồn với đích, xử lý trùng tên và chặn những đợt chép không thể an toàn.

use crate::{copy_file::MAX_NAME, types::*, win};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

/// FAT/exFAT làm tròn giờ sửa tới 2 giây; FILETIME tính bằng 100 ns.
const TIME_SLACK: u64 = 2 * 10_000_000;
const FAT32_LIMIT: u64 = 1 << 32;
/// 02/01/1980 tính bằng FILETIME: FAT không lưu được ngày sớm hơn, dư một ngày cho múi giờ.
pub(crate) const FAT_EPOCH: u64 = (11_644_473_600 + 3653 * 86_400) * 10_000_000;

fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// Nhớ tên có sẵn trong từng thư mục đích để không phải hỏi ổ đĩa cho từng file.
#[derive(Default)]
struct DestNames(HashMap<PathBuf, HashSet<String>>);

impl DestNames {
    fn contains(&mut self, p: &Path) -> bool {
        let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else {
            return false;
        };
        self.0
            .entry(dir.to_path_buf())
            .or_insert_with(|| {
                fs::read_dir(dir).map_or(HashSet::new(), |entries| {
                    entries
                        .flatten()
                        .map(|e| key(Path::new(&e.file_name())))
                        .collect()
                })
            })
            .contains(&key(Path::new(name)))
    }
}

/// Đọc lại cả hai đầu từ file thật: số liệu khi liệt kê thư mục có thể đã cũ,
/// mà kết luận "giống" sai thì file sẽ không được chép.
fn is_identical(item: &Item, dst: &Path) -> io::Result<bool> {
    // symlink_metadata: link ở đích trỏ về nguồn không phải là một bản sao.
    let (s, d) = (fs::metadata(&item.src)?, fs::symlink_metadata(dst)?);
    let same_time = |t: u64| t.abs_diff(d.last_write_time()) <= TIME_SLACK;
    let modified = s.last_write_time();
    Ok(d.is_file()
        && s.len() == d.len()
        && (same_time(modified) || (modified < FAT_EPOCH && same_time(FAT_EPOCH))))
}

/// Cắt theo đơn vị UTF-16 vì giới hạn tên của Windows tính như vậy, không cắt đôi một ký tự.
fn shorten(name: &OsStr, max: usize) -> OsString {
    let mut units: Vec<u16> = name.encode_wide().collect();
    if units.len() > max {
        units.truncate(max);
        units.pop_if(|u| (0xD800..0xDC00).contains(u));
    }
    OsString::from_wide(&units)
}

fn numbered(dst: &Path, n: u32) -> PathBuf {
    let mut tail = OsString::from(format!(" ({n})"));
    if let Some(ext) = dst.extension() {
        tail.push(".");
        tail.push(ext);
    }
    let room = MAX_NAME.saturating_sub(tail.encode_wide().count());
    let mut name = shorten(dst.file_stem().unwrap_or_default(), room);
    name.push(tail);
    dst.with_file_name(name)
}

enum Verdict {
    Copy { dst: PathBuf, replace: bool },
    Identical { dst: PathBuf },
    SkippedConflict,
    Blocked,
}

/// Trả về cách xử lý một file, kèm cờ "trùng tên mà khác với file có sẵn ở đích".
fn decide(
    item: &Item,
    wanted: PathBuf,
    policy: ConflictPolicy,
    taken: &HashSet<String>,
    existing: &mut DestNames,
) -> (Verdict, bool) {
    // Hai nguồn trùng tên nhau: luôn đánh số, không bao giờ đè lên nhau.
    let claimed = taken.contains(&key(&wanted));
    if !claimed {
        if !existing.contains(&wanted) {
            return (
                Verdict::Copy {
                    dst: wanted,
                    replace: false,
                },
                false,
            );
        }
        if wanted.is_dir() {
            return (Verdict::Blocked, false);
        }
        if is_identical(item, &wanted).unwrap_or(false) {
            return (Verdict::Identical { dst: wanted }, false);
        }
        // Lần trước đã giữ cả hai: bản của file này là bản đánh số, không được đè lên bản kia.
        let kept = (2..)
            .map(|n| numbered(&wanted, n))
            .take_while(|d| existing.contains(d))
            .find(|d| !taken.contains(&key(d)) && is_identical(item, d).unwrap_or(false));
        if let Some(dst) = kept {
            return (Verdict::Identical { dst }, false);
        }
        match policy {
            ConflictPolicy::Overwrite => {
                return (
                    Verdict::Copy {
                        dst: wanted,
                        replace: true,
                    },
                    true,
                );
            }
            ConflictPolicy::Skip => return (Verdict::SkippedConflict, true),
            ConflictPolicy::KeepBoth => {}
        }
    }
    let mut n = 2;
    loop {
        let dst = numbered(&wanted, n);
        if !taken.contains(&key(&dst)) {
            if !existing.contains(&dst) {
                return (
                    Verdict::Copy {
                        dst,
                        replace: false,
                    },
                    !claimed,
                );
            }
            if is_identical(item, &dst).unwrap_or(false) {
                return (Verdict::Identical { dst }, false);
            }
        }
        n += 1;
    }
}

/// Bị huỷ thì trả về kế hoạch dở; nơi gọi phải tự xem `cancel`.
pub fn plan(scan: Scan, dest: &Path, policy: ConflictPolicy, cancel: &AtomicBool) -> Plan {
    let live = || !cancel.load(Relaxed);
    let mut out = Plan {
        ignored: scan.ignored,
        errors: scan.errors,
        ..Default::default()
    };
    // File không được nhận tên của một thư mục trong cùng đợt.
    let mut taken = HashSet::new();
    let mut blocked: Vec<PathBuf> = vec![];
    for (src, rel) in scan.dirs.into_iter().take_while(|_| live()) {
        let dst = dest.join(rel);
        if blocked.iter().any(|b| dst.starts_with(b)) {
            continue;
        }
        let exists = dst.exists();
        if exists && !dst.is_dir() {
            out.errors.push(FileError {
                path: crate::show(&dst),
                message: "Ở đích đã có file trùng tên với thư mục cần chép. Hãy đổi tên hoặc dời file đó.".into(),
            });
            blocked.push(dst);
            continue;
        }
        taken.insert(key(&dst));
        let real = exists.then(|| canonical(&dst));
        out.dirs.push(PlannedDir { src, dst, real });
    }
    let mut existing = DestNames::default();
    for item in scan.files.into_iter().take_while(|_| live()) {
        let wanted = dest.join(&item.rel);
        if blocked.iter().any(|b| wanted.starts_with(b)) {
            continue;
        }
        let (verdict, conflict) = decide(&item, wanted, policy, &taken, &mut existing);
        out.conflicts += conflict as u64;
        match verdict {
            Verdict::Copy { dst, replace } => {
                taken.insert(key(&dst));
                out.bytes += item.size;
                out.copies.push(PlannedCopy { item, dst, replace });
            }
            Verdict::Identical { dst } => {
                taken.insert(key(&dst));
                out.identical += 1;
            }
            Verdict::SkippedConflict => out.skipped_conflicts += 1,
            Verdict::Blocked => out.errors.push(FileError {
                path: crate::show(&item.src),
                message: "Ở đích đã có thư mục trùng tên với file này.".into(),
            }),
        }
    }
    out
}

/// Đường dẫn thật, chữ thường, để so sánh; phần chưa tồn tại được giữ nguyên.
pub(crate) fn canonical(p: &Path) -> PathBuf {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let real = abs
        .ancestors()
        .find_map(|a| {
            let rest = abs.strip_prefix(a).ok()?;
            let base = fs::canonicalize(a).ok()?;
            // join("") thêm dấu "\" ở cuối, làm lệch phép so sánh.
            Some(if rest.as_os_str().is_empty() {
                base
            } else {
                base.join(rest)
            })
        })
        .unwrap_or(abs);
    PathBuf::from(key(&real))
}

/// Có thư mục con ở đích là lối tắt sang ổ khác hay không.
pub fn crosses_volume(plan: &Plan, dest: &Path) -> bool {
    let dest = canonical(dest);
    let real = plan.dirs.iter().filter_map(|d| d.real.as_ref());
    real.into_iter()
        .any(|d| d.components().next() != dest.components().next())
}

/// Chỗ trống cần nhất tại một thời điểm: file cũ chỉ được thay sau khi file mới đã ghi xong.
fn peak_space(copies: &[PlannedCopy]) -> u64 {
    let (mut used, mut peak) = (0i128, 0i128);
    for c in copies {
        peak = peak.max(used + c.item.size as i128);
        let old = if c.replace {
            fs::metadata(&c.dst).map_or(0, |m| m.len())
        } else {
            0
        };
        used += c.item.size as i128 - old as i128;
    }
    peak as u64
}

/// Điều người dùng thấy trước khi chép.
pub fn preview(plan: &Plan, problem: Option<Problem>) -> Preview {
    // Chỗ trống được tính cho "Giữ cả hai"; ghi đè hoặc bỏ qua có thể vẫn đủ, nên phải hỏi đã.
    // Lúc chép, `check` tính lại theo đúng lựa chọn.
    let problem =
        problem.filter(|p| !(plan.conflicts > 0 && matches!(p, Problem::NotEnoughSpace { .. })));
    if let Some(p) = problem {
        return Preview {
            problem: Some(p.to_string()),
            ..Default::default()
        };
    }
    Preview {
        files: plan.copies.len() as u64,
        bytes: plan.bytes,
        identical: plan.identical,
        conflicts: plan.conflicts,
        ignored: plan.ignored.len() as u64,
        errors: plan.errors.len() as u64,
        problem: None,
    }
}

pub fn check(sources: &[PathBuf], dest: &Path, plan: &Plan, disk: &DiskInfo) -> Option<Problem> {
    if sources.is_empty() {
        return Some(Problem::NoSource);
    }
    if disk.remote
        || sources
            .iter()
            .any(|s| win::disk_info(s).is_ok_and(|d| d.remote))
    {
        return Some(Problem::NetworkDrive);
    }
    let real_dest = canonical(dest);
    let real_sources: Vec<_> = sources.iter().map(|s| (canonical(s), s.is_dir())).collect();
    for (source, _) in &real_sources {
        // starts_with so theo từng thành phần: "H:\Anh2" không nằm trong "H:\Anh".
        if real_dest.starts_with(source) {
            return Some(Problem::DestInsideSource);
        }
        if source.parent() == Some(&real_dest) {
            return Some(Problem::SameFolder);
        }
    }
    // Đích nằm ngoài nguồn vẫn chưa đủ: chép "T\Anh\Anh" vào "T" sẽ ghi vào "T\Anh", và nếu bên trong
    // còn một "Anh" nữa thì ghi thẳng vào nguồn. Thư mục chưa tồn tại không thể nằm trong nguồn.
    for dir in &plan.dirs {
        let Some(real) = &dir.real else { continue };
        let touches = |(source, is_dir): &(PathBuf, bool)| {
            // Nguồn là file lẻ: chặn cả thư mục chứa nó, rộng hơn mức cần nhưng chắc chắn.
            if *is_dir {
                real.starts_with(source)
            } else {
                source.parent() == Some(real)
            }
        };
        if real_sources.iter().any(touches) {
            return Some(Problem::WouldTouchSource {
                path: crate::show(&dir.dst),
            });
        }
    }
    if disk.fs == "FAT32"
        && let Some(c) = plan.copies.iter().find(|c| c.item.size >= FAT32_LIMIT)
    {
        return Some(Problem::TooBigForFat32 {
            path: crate::show(&c.item.src),
        });
    }
    let need = peak_space(&plan.copies);
    (need > disk.free).then_some(Problem::NotEnoughSpace {
        need,
        free: disk.free,
    })
}
