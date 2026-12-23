import type { DiskInfo, Preview, Report } from "./api";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function bytes(n: number): string {
  let i = 0;
  while (i < UNITS.length - 1 && Math.round(n) >= 1024) {
    n /= 1024;
    i++;
  }
  const text = n.toFixed(i > 0 && n < 100 ? 1 : 0).replace(/\.0$/, "");
  return `${text.replace(".", ",")} ${UNITS[i]}`;
}

export const count = (n: number) => n.toLocaleString("vi-VN");

function duration(secs: number): string {
  const s = Math.round(secs);
  if (s < 60) return `${s} giây`;
  const m = Math.round(s / 60);
  if (m < 60) return `${m} phút`;
  return `${Math.floor(m / 60)} giờ${m % 60 ? ` ${m % 60} phút` : ""}`;
}

export function eta(secs: number): string {
  if (!Number.isFinite(secs)) return "đang tính thời gian";
  return secs < 10 ? "còn vài giây" : `còn ${duration(secs)}`;
}

export const took = (ms: number) => (ms < 1000 ? "dưới 1 giây" : duration(ms / 1000));

/** Cắt ở giữa để còn thấy cả ổ đĩa lẫn tên file. */
export function middle(text: string, max: number): string {
  if (text.length <= max) return text;
  const head = Math.ceil((max - 1) / 3);
  return `${text.slice(0, head)}…${text.slice(head + 1 - max)}`;
}

export function diskLine(d: DiskInfo): string {
  const kind = d.removable ? "USB" : d.kind.toUpperCase();
  return [d.label, kind, `còn ${bytes(d.free)}`].filter(Boolean).join(" · ");
}

export function describe(p: Preview): string {
  const main = p.files
    ? `Sẽ chép ${count(p.files)} file, ${bytes(p.bytes)}.`
    : !p.errors && !p.ignored && "Không có gì mới.";
  return [
    main,
    p.identical && `${count(p.identical)} file đã có sẵn ở đích.`,
    p.ignored && `${count(p.ignored)} mục bị bỏ qua.`,
    p.errors && `Có ${count(p.errors)} mục không chép được.`,
  ]
    .filter(Boolean)
    .join(" ");
}

export type Tone = "ok" | "warn" | "bad";

export function conclude(r: Report): [Tone, string] {
  const files = `${count(r.copied)} file`;
  if (r.status.kind === "stopped") return ["bad", r.status.reason];
  if (r.status.kind === "cancelled")
    return ["warn", r.copied ? `Đã huỷ. ${files} chép xong trước đó vẫn còn ở đích.` : "Đã huỷ."];
  if (r.errors.length)
    return ["bad", `Có ${count(r.errors.length)} lỗi. Đã chép xong ${files}.`];
  if (!r.copied && r.ignored.length)
    return ["warn", `Không chép file nào. Có ${count(r.ignored.length)} mục bị bỏ qua.`];
  if (!r.copied && r.skippedConflicts)
    return [
      "warn",
      `Không chép file nào. Có ${count(r.skippedConflicts)} file trùng tên nhưng khác nhau, giữ nguyên bản ở đích.`,
    ];
  if (!r.copied) return ["ok", "Không có gì mới để chép."];
  return [
    "ok",
    `Đã chép xong ${files}, ${r.verified ? "đọc lại từ đĩa đều khớp" : "chưa kiểm tra"}.`,
  ];
}
