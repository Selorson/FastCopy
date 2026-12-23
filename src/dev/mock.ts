// Chỉ nạp khi chạy `npm run dev` trong trình duyệt, để xem giao diện mà không cần Tauri.
// ?view=pick|filled|conflict|running|closing|result|errors|stopped|long
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { PathInfo, Preview, Report } from "../lib/api";
import { JobStore } from "../lib/job.svelte";

const view = new URLSearchParams(location.search).get("view") ?? "pick";
const long = view === "long";
const from = long
  ? ["H:\\Ảnh gia đình\\2024\\Tháng mười hai\\Chuyến đi Đà Lạt cùng ông bà\\Ngày thứ nhất", "D:\\Nhạc", "D:\\Phim", "D:\\Tài liệu", "D:\\Dự án", "D:\\Sao lưu"]
  : ["H:\\Ảnh gia đình"];

const info = (path: string): PathInfo => ({
  path,
  isDir: true,
  disk: {
    disks: [path[0] === "H" ? 2 : 0], kind: path[0] === "D" ? "ssd" : "hdd",
    removable: path[0] === "H", remote: false, fs: "NTFS",
    label: path[0] === "H" ? "Transcend" : "", free: 650e9, total: 1e12,
  },
});
const preview: Preview = {
  files: 12480, bytes: 58.4e9, identical: 312, conflicts: view === "conflict" ? 24 : 0,
  ignored: 0, errors: 0, problem: null,
};
const report: Report = {
  status: view === "stopped"
    ? { kind: "stopped", reason: "Ổ đích đã bị ngắt kết nối. Cắm lại rồi bấm Chạy lại." }
    : { kind: "done" },
  copied: 12480, bytes: 58.4e9, identical: 312, skippedConflicts: 0,
  ignored: view === "errors" ? ["H:\\Ảnh gia đình\\cũ.fcpart"] : [],
  errors: view === "errors"
    ? Array.from({ length: 9 }, (_, i) => ({
        path: `${long ? from[0] : "H:\\Ảnh gia đình"}\\Tháng mười hai\\IMG_00${i}.jpg`,
        message: "File đang được chương trình khác dùng.",
      }))
    : [],
  verified: view !== "errors", ejectHint: view !== "stopped", elapsedMs: 1_520_000,
};

mockWindows("main");
mockIPC(
  (cmd, args: any) => {
    if (cmd === "path_info") return info(args.path);
    if (cmd === "prepare") return preview;
    if (cmd === "plugin:dialog|open") return args.options.multiple ? ["D:\\Nhạc"] : "F:\\Backup";
    if (cmd !== "start") return null;
    if (!["running", "closing"].includes(view)) return report;
    args.onProgress.onmessage({
      workDone: 41.7e9, workTotal: 116.8e9, filesDone: 4216, filesTotal: 12480,
      bytesPerSec: 148e6, current: "Tháng mười hai - Đà Lạt - IMG_20241224_183045.jpg",
    });
    return new Promise(() => {});
  },
  { shouldMockEvents: true },
);

export const job = new JobStore();
if (view !== "pick") {
  await job.addSources(from);
  await job.setDest(long ? "F:\\Sao lưu máy tính cũ\\Năm 2024\\Ảnh và video chưa phân loại" : "F:\\Backup");
  if (!["filled", "long"].includes(view)) void job.begin();
}
if (view === "closing") {
  const { emit } = await import("@tauri-apps/api/event");
  setTimeout(() => void emit("tauri://close-requested"), 300);
}
