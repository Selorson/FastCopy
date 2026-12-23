import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { PathInfo, Preview, Report } from "./api";
import { JobStore } from "./job.svelte";

const info = (path: string, isDir = true): PathInfo => ({
  path,
  isDir,
  disk: {
    disks: [0], kind: "hdd", removable: false, remote: false,
    fs: "NTFS", label: "", free: 1e12, total: 2e12,
  },
});
const preview = (over: Partial<Preview> = {}): Preview => ({
  files: 3, bytes: 3000, identical: 0, conflicts: 0, ignored: 0, errors: 0, problem: null, ...over,
});
const report: Report = {
  status: { kind: "done" }, copied: 3, bytes: 3000, identical: 0, skippedConflicts: 0,
  ignored: [], errors: [], verified: true, ejectHint: false, elapsedMs: 10,
};

type Args = Record<string, any>;
let calls: { cmd: string; args: Args }[];
let answer: Record<string, (args: Args) => unknown>;
let job: JobStore;
const starts = () => calls.filter((c) => c.cmd === "start");

beforeEach(async () => {
  (globalThis as any).window ??= globalThis;
  calls = [];
  answer = {
    path_info: (a) => info(a.path, !a.path.endsWith(".txt")),
    prepare: () => preview(),
    start: () => report,
    cancel: () => null,
  };
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: args as Args });
    return answer[cmd](args as Args);
  });
  job = new JobStore();
  await job.addSources(["D:\\Ảnh"]);
  await job.setDest("F:\\Backup");
});
afterEach(clearMocks);

test("không trùng thì chạy thẳng", async () => {
  await job.begin();
  expect(starts()[0].args.options).toEqual({ verify: true, conflict: "keepBoth" });
  expect(starts()[0].args).toMatchObject({ sources: ["D:\\Ảnh"], dest: "F:\\Backup" });
  expect(job.view).toBe("result");
  expect(job.report).toEqual(report);
});

test("có trùng thì hỏi trước", async () => {
  answer.prepare = () => preview({ conflicts: 2 });
  await job.begin();
  expect(job.view).toBe("conflict");
  expect(starts()).toHaveLength(0);
  await job.choose("skip");
  expect(starts()[0].args.options.conflict).toBe("skip");
  expect(job.view).toBe("result");
});

test("bấm hai lần chỉ chạy một", async () => {
  await Promise.all([job.begin(), job.begin()]);
  expect(starts()).toHaveLength(1);
});

test("kết quả quét cũ không đè kết quả mới", async () => {
  let finishOld!: (p: Preview) => void;
  answer.prepare = (a) =>
    a.dest === "E:\\Cũ" ? new Promise((r) => (finishOld = r)) : preview({ files: 9 });
  const old = job.setDest("E:\\Cũ");
  await new Promise((r) => setTimeout(r));
  await job.setDest("E:\\Mới");
  finishOld(preview({ files: 1 }));
  await old;
  expect(job.dest?.path).toBe("E:\\Mới");
  expect(job.preview?.files).toBe(9);
  expect(job.scanning).toBe(false);
});

test("có problem thì ở lại màn chọn", async () => {
  const problem = "Thư mục đích đang nằm trong nguồn. Hãy chọn đích khác.";
  answer.prepare = () => preview({ problem });
  await job.begin();
  expect([job.view, job.error]).toEqual(["pick", problem]);
  expect(starts()).toHaveLength(0);
});

test("thiếu nguồn hoặc đích thì nói thiếu gì", async () => {
  const empty = new JobStore();
  await empty.begin();
  expect(empty.error).toBe("Hãy chọn file hoặc thư mục cần chép.");
  await empty.addSources(["D:\\Ảnh"]);
  await empty.begin();
  expect(empty.error).toBe("Hãy chọn nơi chép đến.");
  expect(starts()).toHaveLength(0);
});

test("thả file vào ô đích bị từ chối", async () => {
  await job.setDest("F:\\ghi chú.txt");
  expect(job.error).toBe("Nơi chép đến phải là thư mục hoặc ổ đĩa.");
  expect(job.dest?.path).toBe("F:\\Backup");
});

test("nguồn trùng không thêm hai lần", async () => {
  await job.addSources(["d:\\ảnh", "D:\\Nhạc", "D:\\Nhạc"]);
  expect(job.sources.map((s) => s.path)).toEqual(["D:\\Ảnh", "D:\\Nhạc"]);
});

test("nguồn không đọc được thì báo, các nguồn khác vẫn vào", async () => {
  answer.path_info = (a) => {
    if (a.path === "H:\\Mất") throw "Không tìm thấy file hoặc thư mục.";
    return info(a.path);
  };
  await job.addSources(["H:\\Mất", "D:\\Nhạc"]);
  expect(job.sources.map((s) => s.path)).toEqual(["D:\\Ảnh", "D:\\Nhạc"]);
  expect(job.error).toContain("Không tìm thấy file hoặc thư mục.");
});

test("start lỗi thì về màn chọn và báo", async () => {
  answer.start = () => {
    throw "Đang chép, hãy đợi hoặc bấm Huỷ.";
  };
  await job.begin();
  expect([job.view, job.error]).toEqual(["pick", "Đang chép, hãy đợi hoặc bấm Huỷ."]);
});

test("chạy lại dùng đúng nguồn, đích và lựa chọn trùng cũ", async () => {
  answer.prepare = () => preview({ conflicts: 1 });
  job.verify = false;
  await job.begin();
  await job.choose("overwrite");
  await job.retry();
  expect(starts()).toHaveLength(2);
  expect(starts()[1].args).toMatchObject({
    sources: ["D:\\Ảnh"], dest: "F:\\Backup", options: { verify: false, conflict: "overwrite" },
  });
});

test("chép tiếp xoá nguồn, giữ đích", async () => {
  await job.begin();
  job.reset();
  expect([job.view, job.sources.length, job.dest?.path]).toEqual(["pick", 0, "F:\\Backup"]);
});

/** Trả lời path_info chậm cho tới khi gọi hàm được trả về. */
function slow(path: string) {
  let finish!: () => void;
  const gate = new Promise<void>((r) => (finish = r));
  answer.path_info = async (a) => {
    if (a.path === path) await gate;
    return info(a.path);
  };
  return finish;
}

test("bấm Bắt đầu khi đang thêm nguồn thì đợi đủ nguồn", async () => {
  const finish = slow("H:\\Chậm");
  const adding = job.addSources(["D:\\Nhạc", "H:\\Chậm"]);
  expect(job.scanning).toBe(true);
  const started = job.begin();
  await new Promise((r) => setTimeout(r));
  expect(starts()).toHaveLength(0);
  finish();
  await Promise.all([adding, started]);
  expect(starts()[0].args.sources).toEqual(["D:\\Ảnh", "D:\\Nhạc", "H:\\Chậm"]);
});

test("bấm Bắt đầu khi đang đổi đích thì chép vào đích mới", async () => {
  const finish = slow("H:\\Mới");
  const changing = job.setDest("H:\\Mới");
  const started = job.begin();
  finish();
  await Promise.all([changing, started]);
  expect(starts()[0].args.dest).toBe("H:\\Mới");
});

test("nguồn đang thêm bị lỗi thì không tự chép phần còn lại", async () => {
  answer.path_info = () => {
    throw "Ổ đĩa đã bị ngắt kết nối.";
  };
  void job.addSources(["H:\\Mất"]);
  await job.begin();
  expect(starts()).toHaveLength(0);
  expect([job.view, job.scanning]).toEqual(["pick", false]);
  expect(job.error).toContain("Ổ đĩa đã bị ngắt kết nối.");
});
