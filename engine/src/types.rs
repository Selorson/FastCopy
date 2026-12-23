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
    pub dirs: Vec<PathBuf>,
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

#[derive(Debug, Default)]
pub struct Plan {
    pub copies: Vec<PlannedCopy>,
    pub dirs: Vec<PathBuf>,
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
    SameFolder,
    NetworkDrive,
    NotEnoughSpace { need: u64, free: u64 },
    TooBigForFat32 { path: String },
}
