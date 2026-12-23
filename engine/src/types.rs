use serde::{Deserialize, Serialize};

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
