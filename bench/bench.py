"""So tốc độ fcp với robocopy và CopyFileExW (cách của Explorer).

    python bench/bench.py big   <thư mục nguồn> <thư mục đích> [--mb 512]
    python bench/bench.py small <thư mục nguồn> <thư mục đích> [--kb 16] [--count 400]

Chỉ ghi trong <thư mục>/_fcbench_tmp do chính nó tạo và xoá. Đặt biến FCP để chỉ tới fcp.exe khác.
"""
import argparse, ctypes, os, shutil, statistics, subprocess, time
from ctypes import wintypes as W
from pathlib import Path

k = ctypes.WinDLL("kernel32", use_last_error=True)
k.CreateFileW.restype = W.HANDLE
k.CreateFileW.argtypes = [W.LPCWSTR, W.DWORD, W.DWORD, ctypes.c_void_p, W.DWORD, W.DWORD, W.HANDLE]
k.FlushFileBuffers.argtypes = k.CloseHandle.argtypes = [W.HANDLE]
k.CopyFileExW.argtypes = [W.LPCWSTR, W.LPCWSTR] + [ctypes.c_void_p] * 3 + [W.DWORD]
FCP = os.environ.get("FCP") or str(Path(__file__).parents[1] / "target/release/fcp.exe")


def ck(ok):
    if not ok:
        raise ctypes.WinError(ctypes.get_last_error())


def opened(path, access, flags):
    h = k.CreateFileW(str(path), access, 3, None, 3, flags, None)
    if h in (None, ctypes.c_void_p(-1).value):
        raise ctypes.WinError(ctypes.get_last_error())
    return h


def purge(path):  # mở không đệm khiến Windows bỏ cache của file
    k.CloseHandle(opened(path, 0x80000000, 0x20000000))


def flush(path):
    h = opened(path, 0x40000000, 0)
    ck(k.FlushFileBuffers(h))
    k.CloseHandle(h)


def evict(junk):  # đọc 320 MB khác để đẩy dữ liệu nguồn khỏi bộ đệm trong chính ổ đĩa
    purge(junk)
    with open(junk, "rb", buffering=0) as f:
        while f.read(1 << 24):
            pass


def fcp(src, dst):
    subprocess.run([FCP, str(src), str(dst), "--no-verify"], check=True, stdout=subprocess.DEVNULL)


def robocopy(*extra):
    def go(src, dst):
        r = subprocess.run(["robocopy", str(src), str(dst / src.name), "/E", "/R:0", "/NP", "/NFL", "/NDL", *extra], stdout=subprocess.DEVNULL)
        assert r.returncode < 8, r.returncode
        for f in (dst / src.name).iterdir():  # fcp đã ép ghi xuống đĩa, nên tính cả phần đó cho robocopy
            flush(f)
    return go


def explorer(src, dst):
    (dst / src.name).mkdir()
    for f in src.iterdir():
        ck(k.CopyFileExW(str(f), str(dst / src.name / f.name), None, None, None, 0))
        flush(dst / src.name / f.name)


a = argparse.ArgumentParser()
a.add_argument("mode", choices=["big", "small"])
a.add_argument("src"), a.add_argument("dst")
for name, default in (("mb", 512), ("kb", 16), ("count", 400), ("rounds", 5)):
    a.add_argument(f"--{name}", type=int, default=default)
a.add_argument("--only", help="vd: fcp,CopyFileEx")
a = a.parse_args()

count, size = (1, a.mb << 20) if a.mode == "big" else (a.count, a.kb << 10)
sizes = [size] * count
ways = {"fcp": fcp, "robocopy": robocopy("/J" if a.mode == "big" else "/MT:32"), "CopyFileEx": explorer}
if a.only:
    ways = {n: ways[n] for n in a.only.split(",")}

S, D = Path(a.src) / "_fcbench_tmp", Path(a.dst) / "_fcbench_tmp"
S.mkdir()
try:
    D.mkdir()
    src = S / "du-lieu"
    src.mkdir()
    for i, size in enumerate(sizes):
        with open(src / f"{i:05}.bin", "wb") as f:
            for off in range(0, size, 1 << 24):
                f.write(os.urandom(min(1 << 24, size - off)))
            f.flush(), os.fsync(f.fileno())
    junk = S / "junk"
    with open(junk, "wb") as f:
        for _ in range(20):
            f.write(os.urandom(1 << 24))
        f.flush(), os.fsync(f.fileno())
    total, times, names = sum(sizes), {n: [] for n in ways}, list(ways)
    for r in range(a.rounds):
        for n in names[r % len(names):] + names[: r % len(names)]:
            for f in src.iterdir():
                purge(f)
            evict(junk)
            t = time.perf_counter()
            ways[n](src, D)
            times[n].append(time.perf_counter() - t)
            assert sum(f.stat().st_size for f in (D / src.name).iterdir()) == total
            shutil.rmtree(D / src.name)
    print(f"{a.mode} {a.src} -> {a.dst} | {len(sizes)} x {sizes[0] >> 10} KB")
    for n, v in times.items():
        m = statistics.median(v)
        print(f"  {n:16} {total / m / 1e6:7.0f} MB/s {len(sizes) / m:7.0f} file/s   " + " ".join(f"{x:.2f}" for x in v))
finally:
    for p in (S, D):
        if p.exists():
            shutil.rmtree(p)
