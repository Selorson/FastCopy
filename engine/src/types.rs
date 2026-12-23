use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DriveKind {
    Ssd,
    /// Cũng dùng khi ổ không cho biết loại: cách chép cho HDD an toàn với mọi ổ.
    Hdd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub disks: Vec<u32>,
    pub kind: DriveKind,
    pub removable: bool,
    pub remote: bool,
    pub fs: String,
    pub label: String,
    pub free: u64,
    pub total: u64,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub src: PathBuf,
    /// Đường dẫn tương đối so với thư mục đích.
    pub rel: PathBuf,
    pub size: u64,
    /// Hai mốc giờ theo FILETIME (đơn vị 100 ns).
    pub created: u64,
    pub modified: u64,
    pub attrs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Scan {
    pub files: Vec<Item>,
    /// Đường dẫn ở nguồn và đường dẫn tương đối so với đích; thư mục cha đứng trước.
    pub dirs: Vec<(PathBuf, PathBuf)>,
    pub ignored: Vec<String>,
    pub errors: Vec<FileError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictPolicy {
    Overwrite,
    KeepBoth,
    Skip,
}

#[derive(Debug, Clone)]
pub struct PlannedCopy {
    pub item: Item,
    pub dst: PathBuf,
    pub replace: bool,
}

#[derive(Debug, Clone)]
pub struct PlannedDir {
    pub src: PathBuf,
    pub dst: PathBuf,
    /// Đường dẫn thật nếu thư mục đã có ở đích.
    pub real: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub copies: Vec<PlannedCopy>,
    pub dirs: Vec<PlannedDir>,
    pub bytes: u64,
    pub identical: u64,
    pub conflicts: u64,
    pub skipped_conflicts: u64,
    pub ignored: Vec<String>,
    pub errors: Vec<FileError>,
}

/// Lý do không bắt đầu chép. Phát hiện trước khi ghi bất cứ gì.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Problem {
    NoSource,
    DestInsideSource,
    WouldTouchSource { path: String },
    SameFolder,
    NetworkDrive,
    NotEnoughSpace { need: u64, free: u64 },
    TooBigForFat32 { path: String },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub verify: bool,
    pub conflict: ConflictPolicy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub files: u64,
    pub bytes: u64,
    pub identical: u64,
    pub conflicts: u64,
    pub ignored: u64,
    /// Số mục chắc chắn không chép được (không đọc được, link…).
    pub errors: u64,
    /// Câu giải thích vì sao chưa chép được.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Khi bật kiểm tra, mỗi byte được tính hai lần: ghi và đọc lại.
    pub work_done: u64,
    pub work_total: u64,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_per_sec: u64,
    pub current: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Status {
    Done,
    Cancelled,
    Stopped { reason: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub status: Status,
    pub copied: u64,
    pub bytes: u64,
    pub identical: u64,
    pub skipped_conflicts: u64,
    pub ignored: Vec<String>,
    pub errors: Vec<FileError>,
    pub verified: bool,
    pub eject_hint: bool,
    pub elapsed_ms: u64,
}

fn human(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut x, mut i) = (n as f64, 0);
    while x.round() >= 1024.0 && i + 1 < UNITS.len() {
        x /= 1024.0;
        i += 1;
    }
    let digits = usize::from(i > 0 && x < 100.0);
    let text = format!("{x:.digits$}");
    format!(
        "{} {}",
        text.trim_end_matches(".0").replace('.', ","),
        UNITS[i]
    )
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NoSource => write!(f, "Chưa chọn nguồn."),
            Self::DestInsideSource => {
                write!(f, "Thư mục đích đang nằm trong nguồn. Hãy chọn đích khác.")
            }
            Self::WouldTouchSource { path } => write!(
                f,
                "Chép vào đây sẽ ghi vào chính nguồn, vì {path} vừa là nguồn vừa là nơi nhận. Hãy chọn đích khác."
            ),
            Self::SameFolder => write!(f, "Nguồn đã nằm sẵn trong thư mục đích này."),
            Self::NetworkDrive => {
                write!(
                    f,
                    "App chưa hỗ trợ ổ mạng. Hãy chọn ổ gắn trực tiếp vào máy."
                )
            }
            Self::NotEnoughSpace { need, free } => write!(
                f,
                "Ổ đích không đủ chỗ: cần {}, còn trống {}.",
                human(*need),
                human(*free)
            ),
            Self::TooBigForFat32 { path } => {
                write!(
                    f,
                    "Ổ đích dùng FAT32 nên không chứa được file từ 4 GB: {path}"
                )
            }
        }
    }
}
