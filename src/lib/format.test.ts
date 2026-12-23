import { expect, test } from "vitest";
import type { Preview, Report } from "./api";
import { bytes, conclude, describe, eta, middle } from "./format";

test("dung lượng", () => {
  expect(bytes(0)).toBe("0 B");
  expect(bytes(1023)).toBe("1023 B");
  expect(bytes(1.5 * 1024 ** 3)).toBe("1,5 GB");
  expect(bytes(606.3 * 1024 ** 3)).toBe("606 GB");
  expect(bytes(2 * 1024 ** 2)).toBe("2 MB");
  // Làm tròn không được ra "1024 KB".
  expect(bytes(1024 ** 2 - 1)).toBe("1 MB");
});

test("thời gian còn lại", () => {
  expect(eta(4)).toBe("còn vài giây");
  expect(eta(42)).toBe("còn 42 giây");
  expect(eta(59.8)).toBe("còn 1 phút");
  expect(eta(170)).toBe("còn 3 phút");
  expect(eta(3900)).toBe("còn 1 giờ 5 phút");
  expect(eta(7200)).toBe("còn 2 giờ");
  expect(eta(Infinity)).toBe("đang tính thời gian");
});

test("cắt giữa đường dẫn dài", () => {
  expect(middle("F:\\Backup", 40)).toBe("F:\\Backup");
  const cut = middle("F:\\Ảnh gia đình\\2024\\Tháng mười hai\\Đà Lạt\\IMG_0001.jpg", 32);
  expect(cut.length).toBe(32);
  expect(cut.startsWith("F:\\")).toBe(true);
  expect(cut.endsWith("IMG_0001.jpg")).toBe(true);
});

const report = (over: Partial<Report> = {}): Report => ({
  status: { kind: "done" }, copied: 3, bytes: 3000, identical: 0, skippedConflicts: 0,
  ignored: [], errors: [], verified: true, ejectHint: false, elapsedMs: 10, ...over,
});

test("câu kết luận không nói quá sự thật", () => {
  const error = { path: "D:\\a", message: "lỗi" };
  expect(conclude(report())).toEqual(["ok", "Đã chép xong 3 file, đọc lại từ đĩa đều khớp."]);
  expect(conclude(report({ verified: false }))).toEqual(["ok", "Đã chép xong 3 file, chưa kiểm tra."]);
  expect(conclude(report({ errors: [error] }))).toEqual(["bad", "Có 1 lỗi. Đã chép xong 3 file."]);
  expect(conclude(report({ copied: 0, identical: 5 }))).toEqual([
    "ok", "Không có gì mới để chép.",
  ]);
  expect(conclude(report({ status: { kind: "cancelled" } }))).toEqual([
    "warn", "Đã huỷ. 3 file chép xong trước đó vẫn còn ở đích.",
  ]);
  const reason = "Ổ đích đã bị ngắt kết nối.";
  expect(conclude(report({ status: { kind: "stopped", reason } }))).toEqual(["bad", reason]);
});

test("không chép được gì thì không báo như đã xong", () => {
  expect(conclude(report({ copied: 0, ignored: ["D:\\a"] }))).toEqual([
    "warn", "Không chép file nào. Có 1 mục bị bỏ qua.",
  ]);
  expect(conclude(report({ copied: 0, skippedConflicts: 24 }))).toEqual([
    "warn", "Không chép file nào. Có 24 file trùng tên nhưng khác nhau, giữ nguyên bản ở đích.",
  ]);
  const preview: Preview = {
    files: 0, bytes: 0, identical: 0, conflicts: 0, ignored: 0, errors: 0, problem: null,
  };
  expect(describe(preview)).toBe("Không có gì mới.");
  expect(describe({ ...preview, errors: 2 })).toBe("Có 2 mục không chép được.");
  expect(describe({ ...preview, files: 3, bytes: 2048, identical: 1, ignored: 4 })).toBe(
    "Sẽ chép 3 file, 2 KB. 1 file đã có sẵn ở đích. 4 mục bị bỏ qua.",
  );
});
