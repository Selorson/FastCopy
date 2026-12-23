//! Chép an toàn một file: ghi ra file tạm, ép xuống đĩa, đọc lại từ đĩa, khớp mới đổi tên.

use crate::{
    scan::PART_EXT,
    types::PlannedCopy,
    win::{self, ALIGN, AlignedBuf, RawFile},
};
use std::{
    cell::Cell,
    ffi::OsString,
    fs, io,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread,
};
use xxhash_rust::xxh3::{Xxh3, xxh3_64};

const MB: usize = 1 << 20;
const BLOCK: usize = 4 * MB;
const BLOCKS: usize = 8;
/// Khối đọc trước khi quay sang ghi, để đầu đọc HDD ít phải chạy qua lại.
const ALTERNATE: usize = 256 * MB;
/// Mỗi lần đọc/ghi trong khối trên, để Huỷ có tác dụng ngay.
const STEP: usize = 8 * MB;

const MAX_NAME: usize = 255;
/// READONLY | HIDDEN | SYSTEM | ARCHIVE | NOT_CONTENT_INDEXED: các cờ đặt lại được.
const KEPT_ATTRS: u32 = 0x1 | 0x2 | 0x4 | 0x20 | 0x2000;
const ATTR_NORMAL: u32 = 0x80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    /// Đọc cả file vào RAM.
    Small,
    /// Đọc và ghi song song.
    Parallel,
    /// Đọc đầy một khối lớn rồi mới ghi; dành cho nguồn và đích chung một HDD.
    Alternate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    AfterRead,
    AfterFlush,
}

pub type Hook<'a> = &'a (dyn Fn(Stage, &Path) + Sync);

pub struct Ctx<'a> {
    pub verify: bool,
    /// Ép từng lần đổi tên xuống đĩa; chỉ tắt khi cuối đợt có `sync_volume`.
    pub durable_rename: bool,
    pub cancel: &'a AtomicBool,
    /// Nhận số byte vừa làm xong; âm khi phải làm lại.
    pub work: &'a (dyn Fn(i64) + Sync),
    /// Chỉ test dùng, để gây lỗi đúng lúc.
    pub hook: Option<Hook<'a>>,
}

#[derive(Debug)]
pub enum CopyError {
    Cancelled,
    SourceChanged,
    VerifyFailed,
    Io(io::Error),
}

impl From<io::Error> for CopyError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

type Result<T> = std::result::Result<T, CopyError>;

pub fn temp_path(dst: &Path) -> PathBuf {
    let mut name: OsString = dst.file_name().unwrap_or_default().into();
    name.push(".");
    name.push(PART_EXT);
    if name.encode_wide().count() > MAX_NAME {
        name = format!("{:016x}.{PART_EXT}", xxh3_64(name.as_encoded_bytes())).into();
    }
    dst.with_file_name(name)
}

fn remove_temp(tmp: &Path) {
    // File read-only không xoá được.
    let _ = win::set_attributes(tmp, ATTR_NORMAL);
    let _ = fs::remove_file(tmp);
}

fn round_up(n: usize) -> usize {
    n.next_multiple_of(ALIGN)
}

/// Vùng đệm vừa đủ để lần đọc đầu đã thấy cuối file nếu file nhỏ hơn `max`.
fn buf_len(size: u64, max: usize) -> usize {
    round_up((size + 1).min(max as u64) as usize)
}

struct Attempt<'a> {
    ctx: &'a Ctx<'a>,
    done: Cell<i64>,
}

impl Attempt<'_> {
    fn live(&self) -> Result<()> {
        if self.ctx.cancel.load(Relaxed) {
            Err(CopyError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn worked(&self, n: usize) {
        self.done.set(self.done.get() + n as i64);
        (self.ctx.work)(n as i64);
    }

    fn hook(&self, stage: Stage, p: &Path) {
        if let Some(h) = self.ctx.hook {
            h(stage, p);
        }
    }

    fn small(&self, src: RawFile, dst: &RawFile, size: u64) -> Result<(u64, u128)> {
        let mut buf = vec![0u8; size as usize + 1];
        let n = src.read(&mut buf)?;
        dst.write_all(&buf[..n])?;
        self.worked(n);
        Ok((n as u64, xxhash_rust::xxh3::xxh3_128(&buf[..n])))
    }

    fn parallel(&self, src: RawFile, dst: &RawFile, size: u64) -> Result<(u64, u128)> {
        let block = buf_len(size, BLOCK);
        let count = (size / block as u64 + 1).min(BLOCKS as u64) as usize;
        let (free_tx, free_rx) = mpsc::channel();
        let (full_tx, full_rx) = mpsc::channel::<(AlignedBuf, usize)>();
        for _ in 0..count {
            let _ = free_tx.send(AlignedBuf::new(block)?);
        }
        let cancel = self.ctx.cancel;
        thread::scope(|s| {
            // Mỗi bên giữ đầu kênh của mình: bên nào dừng thì bên kia tự thoát, không treo.
            let reader = s.spawn(move || -> Result<(u64, u128)> {
                let (mut total, mut hash) = (0u64, Xxh3::new());
                while let Ok(mut buf) = free_rx.recv() {
                    if cancel.load(Relaxed) {
                        return Err(CopyError::Cancelled);
                    }
                    let n = src.read(&mut buf)?;
                    hash.update(&buf[..n]);
                    total += n as u64;
                    if full_tx.send((buf, n)).is_err() || n < block {
                        break;
                    }
                }
                Ok((total, hash.digest128()))
            });
            let written = (move || -> io::Result<()> {
                for (buf, n) in full_rx {
                    dst.write_all(&buf[..round_up(n)])?;
                    self.worked(n);
                    let _ = free_tx.send(buf);
                }
                Ok(())
            })();
            let read = reader
                .join()
                .unwrap_or_else(|p| std::panic::resume_unwind(p));
            written?;
            read
        })
    }

    fn alternate(&self, src: RawFile, dst: &RawFile, size: u64) -> Result<(u64, u128)> {
        let mut buf = AlignedBuf::new(buf_len(size, ALTERNATE))?;
        let (mut total, mut hash) = (0u64, Xxh3::new());
        loop {
            let (mut filled, mut eof) = (0, false);
            for step in buf.chunks_mut(STEP) {
                self.live()?;
                let n = src.read(step)?;
                filled += n;
                if n < step.len() {
                    eof = true;
                    break;
                }
            }
            hash.update(&buf[..filled]);
            for step in buf[..round_up(filled)].chunks(STEP) {
                self.live()?;
                dst.write_all(step)?;
            }
            self.worked(filled);
            total += filled as u64;
            if eof {
                return Ok((total, hash.digest128()));
            }
        }
    }

    /// Đọc không đệm: đọc qua cache Windows thì chỉ là so RAM với RAM.
    fn hash_from_disk(&self, p: &Path, size: u64) -> Result<u128> {
        let f = RawFile::open_read(p, true)?;
        let mut buf = AlignedBuf::new(buf_len(size, BLOCK))?;
        let mut hash = Xxh3::new();
        loop {
            self.live()?;
            let n = f.read(&mut buf)?;
            hash.update(&buf[..n]);
            self.worked(n);
            if n < buf.len() {
                return Ok(hash.digest128());
            }
        }
    }

    fn run(&self, p: &PlannedCopy, t: Transfer, tmp: &Path) -> Result<()> {
        self.live()?;
        let before = fs::metadata(&p.item.src)?;
        let size = before.len();
        let unbuffered = t != Transfer::Small;
        let src = RawFile::open_read(&p.item.src, unbuffered)?;
        remove_temp(tmp);
        let dst = RawFile::create(tmp, unbuffered)?;
        if unbuffered && size > 0 {
            dst.preallocate(size)?;
        }
        let (total, hash) = match t {
            Transfer::Small => self.small(src, &dst, size),
            Transfer::Parallel => self.parallel(src, &dst, size),
            Transfer::Alternate => self.alternate(src, &dst, size),
        }?;
        self.hook(Stage::AfterRead, tmp);
        self.live()?;
        let after = fs::metadata(&p.item.src)?;
        if total != size
            || after.len() != size
            || after.last_write_time() != before.last_write_time()
        {
            return Err(CopyError::SourceChanged);
        }
        dst.set_len(size)?;
        dst.set_times(before.creation_time(), before.last_write_time())?;
        dst.flush()?;
        drop(dst);
        self.hook(Stage::AfterFlush, tmp);

        if self.ctx.verify && self.hash_from_disk(tmp, size)? != hash {
            return Err(CopyError::VerifyFailed);
        }
        let attrs = before.file_attributes() & KEPT_ATTRS;
        win::set_attributes(tmp, if attrs == 0 { ATTR_NORMAL } else { attrs })?;
        self.live()?;
        win::publish(tmp, &p.dst, p.replace, self.ctx.durable_rename)?;
        Ok(())
    }
}

pub fn copy_one(p: &PlannedCopy, t: Transfer, ctx: &Ctx) -> Result<()> {
    let tmp = temp_path(&p.dst);
    let mut retried = false;
    loop {
        let attempt = Attempt {
            ctx,
            done: Cell::new(0),
        };
        let result = attempt.run(p, t, &tmp);
        if result.is_err() {
            remove_temp(&tmp);
        }
        if matches!(result, Err(CopyError::VerifyFailed)) && !retried {
            retried = true;
            (ctx.work)(-attempt.done.get());
            continue;
        }
        return result;
    }
}
