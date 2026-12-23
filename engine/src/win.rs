//! Mọi lời gọi Win32 và mọi `unsafe` của engine nằm ở đây.

use crate::types::{DiskInfo, DriveKind};
use std::{
    ffi::{OsStr, OsString, c_void},
    fs::FileTimes,
    io,
    ops::{Deref, DerefMut},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{FileTimesExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    ptr::NonNull,
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_DEVICE_NOT_CONNECTED, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE,
        },
        Storage::FileSystem::*,
        System::{IO::DeviceIoControl, Ioctl::*, Memory::*, Power::*},
    },
    core::PCWSTR,
};

/// Căn lề cho I/O không đệm; đủ cho mọi ổ có sector logic tới 4096 byte.
pub const ALIGN: usize = 4096;

const DRIVE_REMOTE: u32 = 4;

/// `windows::core::Error` mang HRESULT; đổi về mã Win32 gốc để so sánh được.
fn os_err(e: windows::core::Error) -> io::Error {
    let code = e.code().0 as u32;
    let raw = if code >> 16 == 0x8007 {
        code & 0xFFFF
    } else {
        code
    };
    io::Error::from_raw_os_error(raw as i32)
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}

/// Thêm `\\?\` để dùng được đường dẫn dài hơn 260 ký tự và tên kết thúc bằng dấu chấm, dấu cách.
pub fn verbatim(p: &Path) -> io::Result<PathBuf> {
    let text = p.to_string_lossy();
    // `absolute` cắt dấu chấm và dấu cách ở cuối tên, nên chỉ dùng khi đường dẫn thật sự cần chuẩn hoá.
    let drive = text.as_bytes().get(1..3) == Some(br":\");
    let messy = |rest: &str| {
        rest.contains('/')
            || rest
                .trim_end_matches('\\')
                .split('\\')
                .any(|c| ["", ".", ".."].contains(&c))
    };
    let abs = if drive && (text.len() == 3 || !messy(&text[3..])) {
        p.to_path_buf()
    } else {
        std::path::absolute(p)?
    };
    let w: Vec<u16> = abs.as_os_str().encode_wide().collect();
    let starts = |s: &str| w.starts_with(&s.encode_utf16().collect::<Vec<_>>());
    let (prefix, skip) = if starts(r"\\?\") || starts(r"\\.\") {
        ("", 0)
    } else if starts(r"\\") {
        (r"\\?\UNC\", 2)
    } else {
        (r"\\?\", 0)
    };
    let full: Vec<u16> = prefix
        .encode_utf16()
        .chain(w[skip..].iter().copied())
        .collect();
    Ok(OsString::from_wide(&full).into())
}

fn extended(p: &Path) -> io::Result<Vec<u16>> {
    Ok(wide(verbatim(p)?.as_os_str()))
}

pub struct AlignedBuf {
    ptr: NonNull<u8>,
    len: usize,
}

// SAFETY: vùng nhớ thuộc riêng giá trị này, không gắn với thread nào.
unsafe impl Send for AlignedBuf {}

impl AlignedBuf {
    pub fn new(len: usize) -> io::Result<Self> {
        // SAFETY: xin vùng nhớ mới; kết quả null được kiểm tra ngay dưới.
        let p = unsafe { VirtualAlloc(None, len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        match NonNull::new(p.cast()) {
            Some(ptr) => Ok(Self { ptr, len }),
            None => Err(io::Error::last_os_error()),
        }
    }
}

impl Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: vùng nhớ dài `len`, đã được hệ điều hành điền 0.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: như trên, và `&mut self` bảo đảm độc quyền.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        // SAFETY: `ptr` do VirtualAlloc cấp và chỉ được thả một lần.
        let _ = unsafe { VirtualFree(self.ptr.as_ptr().cast(), 0, MEM_RELEASE) };
    }
}

struct Handle(HANDLE);

// SAFETY: HANDLE của file dùng được từ mọi thread.
unsafe impl Send for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle hợp lệ và thuộc riêng giá trị này.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub struct RawFile(Handle);

impl RawFile {
    fn open(
        p: &Path,
        access: u32,
        share: FILE_SHARE_MODE,
        disposition: FILE_CREATION_DISPOSITION,
        unbuffered: bool,
    ) -> io::Result<Self> {
        let path = extended(p)?;
        let mut flags = FILE_FLAG_SEQUENTIAL_SCAN;
        if unbuffered {
            flags |= FILE_FLAG_NO_BUFFERING;
        }
        // SAFETY: `path` kết thúc bằng 0 và sống tới hết lời gọi.
        unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                access,
                share,
                None,
                disposition,
                flags,
                None,
            )
        }
        .map(|h| Self(Handle(h)))
        .map_err(os_err)
    }

    pub fn open_read(p: &Path, unbuffered: bool) -> io::Result<Self> {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        Self::open(p, GENERIC_READ.0, share, OPEN_EXISTING, unbuffered)
    }

    pub fn create(p: &Path, unbuffered: bool) -> io::Result<Self> {
        Self::open(
            p,
            GENERIC_WRITE.0,
            FILE_SHARE_READ,
            CREATE_ALWAYS,
            unbuffered,
        )
    }

    /// Đọc ít hơn `buf.len()` nghĩa là đã tới cuối file; đừng đọc tiếp,
    /// vì khi không đệm thì vị trí lúc đó không còn căn theo sector.
    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        const ERROR_HANDLE_EOF: i32 = 38;
        let mut n = 0u32;
        // SAFETY: `buf` và `n` sống tới hết lời gọi đồng bộ.
        match unsafe { ReadFile(self.0.0, Some(buf), Some(&mut n), None) }.map_err(os_err) {
            Ok(()) => Ok(n as usize),
            Err(e) if e.raw_os_error() == Some(ERROR_HANDLE_EOF) => Ok(0),
            Err(e) => Err(e),
        }
    }

    pub fn write_all(&self, buf: &[u8]) -> io::Result<()> {
        let mut n = 0u32;
        // SAFETY: như `read`.
        unsafe { WriteFile(self.0.0, Some(buf), Some(&mut n), None) }.map_err(os_err)?;
        if n as usize == buf.len() {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        }
    }

    fn set_info<T>(&self, class: FILE_INFO_BY_HANDLE_CLASS, info: &T) -> io::Result<()> {
        let size = size_of::<T>() as u32;
        // SAFETY: `info` đúng kiểu mà `class` yêu cầu (chỉ gọi từ hai hàm dưới).
        unsafe { SetFileInformationByHandle(self.0.0, class, (info as *const T).cast(), size) }
            .map_err(os_err)
    }

    /// Giữ chỗ trên đĩa mà không đổi dung lượng nhìn thấy, để file dở không trông như đủ.
    pub fn preallocate(&self, size: u64) -> io::Result<()> {
        self.set_info(
            FileAllocationInfo,
            &FILE_ALLOCATION_INFO {
                AllocationSize: size as i64,
            },
        )
    }

    pub fn set_len(&self, size: u64) -> io::Result<()> {
        self.set_info(
            FileEndOfFileInfo,
            &FILE_END_OF_FILE_INFO {
                EndOfFile: size as i64,
            },
        )
    }

    pub fn flush(&self) -> io::Result<()> {
        // SAFETY: handle còn mở.
        unsafe { FlushFileBuffers(self.0.0) }.map_err(os_err)
    }

    pub fn set_times(&self, created: u64, modified: u64) -> io::Result<()> {
        let ft = |t: u64| FILETIME {
            dwLowDateTime: t as u32,
            dwHighDateTime: (t >> 32) as u32,
        };
        let (c, m) = (ft(created), ft(modified));
        // SAFETY: hai con trỏ sống tới hết lời gọi.
        unsafe { SetFileTime(self.0.0, Some(&c), None, Some(&m)) }.map_err(os_err)
    }
}

pub fn set_attributes(p: &Path, attrs: u32) -> io::Result<()> {
    let path = extended(p)?;
    // SAFETY: `path` kết thúc bằng 0.
    unsafe { SetFileAttributesW(PCWSTR(path.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attrs)) }
        .map_err(os_err)
}

fn attributes(p: &Path) -> Option<u32> {
    let path = extended(p).ok()?;
    // SAFETY: `path` kết thúc bằng 0.
    let a = unsafe { GetFileAttributesW(PCWSTR(path.as_ptr())) };
    (a != u32::MAX).then_some(a)
}

/// Đưa file tạm sang tên thật. Lỗi thì file cũ ở `dst` còn nguyên.
/// `durable` ép việc đổi tên xuống đĩa ngay; nếu không thì cuối đợt phải gọi `sync_volume`.
pub fn publish(tmp: &Path, dst: &Path, replace: bool, durable: bool) -> io::Result<()> {
    let (from, to) = (extended(tmp)?, extended(dst)?);
    let mut flags = if durable {
        MOVEFILE_WRITE_THROUGH
    } else {
        MOVE_FILE_FLAGS(0)
    };
    let mut restore = None;
    if replace {
        flags |= MOVEFILE_REPLACE_EXISTING;
        // Windows từ chối đè lên file read-only.
        if let Some(a) = attributes(dst).filter(|a| a & FILE_ATTRIBUTE_READONLY.0 != 0) {
            set_attributes(dst, a & !FILE_ATTRIBUTE_READONLY.0)?;
            restore = Some(a);
        }
    }
    // SAFETY: hai đường dẫn kết thúc bằng 0.
    let moved = unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), flags) };
    if let (Err(_), Some(a)) = (&moved, restore) {
        let _ = set_attributes(dst, a);
    }
    moved.map_err(os_err)
}

/// Giữ ngày sửa của thư mục; ngày tạo chỉ đặt cho thư mục do app vừa tạo.
pub fn copy_dir_times(src: &Path, dst: &Path, is_new: bool) -> io::Result<()> {
    let m = std::fs::metadata(src)?;
    let mut times = FileTimes::new().set_modified(m.modified()?);
    if is_new {
        times = times.set_created(m.created()?);
    }
    std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(dst)?
        .set_times(times)
}

/// Ép nhật ký NTFS xuống đĩa. Nhật ký ghi theo thứ tự, nên mọi lần đổi tên trước đó cũng được giữ.
pub fn sync_volume(dir: &Path) -> io::Result<()> {
    let probe = dir.join(format!("fastcopy.{}", crate::scan::PART_EXT));
    let f = RawFile::create(&probe, false)?;
    let synced = f.write_all(&[0]).and_then(|()| f.flush());
    drop(f);
    synced.and(std::fs::remove_file(&probe))
}

/// Lỗi khiến cả đợt không thể tiếp tục: ổ biến mất, đầy, hoặc bị khoá ghi.
pub fn is_fatal(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(19 | 21 | 39 | 55 | 112 | 433 | 1006 | 1167)
    )
}

fn ioctl(h: &Handle, code: u32, input: Option<&STORAGE_PROPERTY_QUERY>) -> Option<Vec<u64>> {
    let mut out = vec![0u64; 128];
    let mut n = 0u32;
    // SAFETY: các con trỏ và độ dài khớp nhau, sống tới hết lời gọi đồng bộ.
    unsafe {
        DeviceIoControl(
            h.0,
            code,
            input.map(|q| (q as *const STORAGE_PROPERTY_QUERY).cast::<c_void>()),
            input.map_or(0, |_| size_of::<STORAGE_PROPERTY_QUERY>() as u32),
            Some(out.as_mut_ptr().cast()),
            (out.len() * 8) as u32,
            Some(&mut n),
            None,
        )
    }
    .ok()
    .map(|()| out)
}

fn u32_at(buf: &[u64], byte: usize) -> u32 {
    (buf[byte / 8] >> (byte % 8 * 8)) as u32
}

struct Device {
    disks: Vec<u32>,
    kind: DriveKind,
    usb: bool,
}

/// Không cần quyền admin: chỉ mở volume để hỏi, quyền truy cập bằng 0.
fn device(root: &[u16]) -> Option<Device> {
    let mut name = [0u16; 64];
    // SAFETY: `root` kết thúc bằng 0; `name` đủ chỗ cho \\?\Volume{GUID}\.
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut name) }.ok()?;
    let volume = wide(from_wide(&name).trim_end_matches('\\').as_ref());
    // SAFETY: `volume` kết thúc bằng 0.
    let h = unsafe {
        CreateFileW(
            PCWSTR(volume.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map(Handle)
    .ok()?;

    let query = |id| STORAGE_PROPERTY_QUERY {
        PropertyId: id,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    // VOLUME_DISK_EXTENTS: số phần tử ở byte 0, mỗi phần tử 24 byte bắt đầu từ byte 8.
    let disks = ioctl(&h, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, None).map_or(vec![], |b| {
        (0..u32_at(&b, 0) as usize)
            .map(|i| u32_at(&b, 8 + i * 24))
            .collect()
    });
    let seek = ioctl(
        &h,
        IOCTL_STORAGE_QUERY_PROPERTY,
        Some(&query(StorageDeviceSeekPenaltyProperty)),
    );
    let bus = ioctl(
        &h,
        IOCTL_STORAGE_QUERY_PROPERTY,
        Some(&query(StorageDeviceProperty)),
    );
    Some(Device {
        disks,
        kind: match seek {
            Some(b) if u32_at(&b, 8) & 0xFF == 0 => DriveKind::Ssd,
            _ => DriveKind::Hdd,
        },
        usb: bus.is_some_and(|b| u32_at(&b, 28) == BusTypeUsb.0 as u32),
    })
}

pub fn disk_info(p: &Path) -> io::Result<DiskInfo> {
    let abs = verbatim(p)?;
    let existing: PathBuf = abs
        .ancestors()
        .find(|a| a.exists())
        .ok_or(io::Error::from_raw_os_error(
            ERROR_DEVICE_NOT_CONNECTED.0 as i32,
        ))?
        .into();
    // Đường dẫn thật: ổ ảo tạo bằng subst không có volume riêng để hỏi.
    let path = extended(&std::fs::canonicalize(&existing).unwrap_or(existing))?;
    let mut root = vec![0u16; path.len() + 2];
    // SAFETY: `path` kết thúc bằng 0; `root` dài hơn `path`.
    unsafe { GetVolumePathNameW(PCWSTR(path.as_ptr()), &mut root) }.map_err(os_err)?;
    let root_ptr = PCWSTR(root.as_ptr());

    let (mut label, mut fs) = ([0u16; 261], [0u16; 261]);
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `root` kết thúc bằng 0; các vùng nhận kết quả sống tới hết lời gọi.
    let remote = unsafe {
        GetVolumeInformationW(root_ptr, Some(&mut label), None, None, None, Some(&mut fs))
            .map_err(os_err)?;
        GetDiskFreeSpaceExW(root_ptr, Some(&mut free), Some(&mut total), None).map_err(os_err)?;
        GetDriveTypeW(root_ptr) == DRIVE_REMOTE
    };
    let dev = if remote { None } else { device(&root) };
    Ok(DiskInfo {
        kind: dev.as_ref().map_or(DriveKind::Hdd, |d| d.kind),
        removable: dev.as_ref().is_some_and(|d| d.usb),
        disks: dev.map_or(vec![], |d| d.disks),
        remote,
        fs: from_wide(&fs),
        label: from_wide(&label),
        free,
        total,
    })
}

/// Giữ máy không tự ngủ. Trạng thái gắn với thread nên phải tạo và thả trên cùng thread.
pub struct AwakeGuard(std::marker::PhantomData<*const ()>);

impl AwakeGuard {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        // SAFETY: chỉ đặt cờ cho thread hiện tại.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self(std::marker::PhantomData)
    }
}

impl Drop for AwakeGuard {
    fn drop(&mut self) {
        // SAFETY: như trên.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}
