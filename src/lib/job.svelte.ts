import * as api from "./api";
import type { ConflictPolicy, PathInfo, Preview, Progress, Report } from "./api";

export type View = "pick" | "conflict" | "running" | "result";

export class JobStore {
  view = $state<View>("pick");
  sources = $state.raw<PathInfo[]>([]);
  dest = $state.raw<PathInfo | null>(null);
  verify = $state(true);
  #preparing = $state(false);
  /** Số lần thêm nguồn, đổi đích chưa xong; ổ đang ngủ có thể mất vài giây. */
  #pending = $state(0);
  cancelling = $state(false);
  preview = $state.raw<Preview | null>(null);
  progress = $state.raw<Progress | null>(null);
  report = $state.raw<Report | null>(null);
  error = $state<string | null>(null);

  #changes = new Set<Promise<void>>();
  /** Lỗi thêm nguồn, đổi đích; lần quét sau không được xoá mất. */
  #failed: string[] = [];
  /** Tăng mỗi khi người dùng sửa lựa chọn. */
  #edits = 0;
  #destAsk = 0;
  #scan = 0;
  #busy = false;

  get scanning() {
    return this.#preparing || this.#pending > 0;
  }

  /** Nhận cả hộp thoại chưa đóng, để Bắt đầu đợi được nó. */
  addSources(paths: string[] | Promise<string[] | null>) {
    return this.#change(paths, (p) => this.#addSources(p));
  }

  setDest(path: string | Promise<string | null>) {
    return this.#change(path, (p) => this.#setDest(p));
  }

  #change<T>(picked: T | Promise<T | null>, work: (value: T) => Promise<void>) {
    if (!this.#changes.size) this.#failed = [];
    const apply = async (value: T) => {
      this.#edits++;
      this.#pending++;
      try {
        await work(value);
      } finally {
        this.#pending--;
      }
    };
    const dialog = async (p: Promise<T | null>) => {
      const value = await p;
      if (value !== null) await apply(value);
    };
    const done = (picked instanceof Promise ? dialog(picked) : apply(picked)).finally(() =>
      this.#changes.delete(done),
    );
    this.#changes.add(done);
    return done;
  }

  async #addSources(paths: string[]) {
    for (const path of paths) {
      try {
        const info = await api.pathInfo(path);
        const same = (s: PathInfo) => s.path.toLowerCase() === info.path.toLowerCase();
        if (!this.sources.some(same)) this.sources = [...this.sources, info];
      } catch (e) {
        this.#failed.push(`${path}: ${e}`);
      }
    }
    await this.refresh();
  }

  removeSource(path: string) {
    this.sources = this.sources.filter((s) => s.path !== path);
    void this.#change(path, () => this.refresh());
  }

  async #setDest(path: string) {
    const ask = ++this.#destAsk;
    try {
      const info = await api.pathInfo(path);
      if (ask !== this.#destAsk) return;
      if (info.isDir) this.dest = info;
      else this.#failed.push("Nơi chép đến phải là thư mục hoặc ổ đĩa.");
    } catch (e) {
      if (ask !== this.#destAsk) return;
      this.#failed.push(`${path}: ${e}`);
    }
    await this.refresh();
  }

  /** Quét lại; chỉ nhận kết quả của lần gọi mới nhất. */
  async refresh() {
    const id = ++this.#scan;
    this.preview = null;
    this.error = this.#failed.join("\n") || null;
    this.#preparing = this.sources.length > 0 && this.dest !== null;
    if (!this.#preparing) return;
    try {
      const p = await api.prepare(this.#paths(), this.dest!.path);
      if (id !== this.#scan) return;
      if (p.problem) this.error = [...this.#failed, p.problem].join("\n");
      else this.preview = p;
    } catch (e) {
      if (id === this.#scan) this.error = String(e);
    } finally {
      if (id === this.#scan) this.#preparing = false;
    }
  }

  begin() {
    return this.#once(async () => {
      if (!this.#changes.size) this.#failed = [];
      const edits = this.#edits;
      if (!(await this.#settled())) return;
      if (!this.sources.length) {
        this.error = "Hãy chọn file hoặc thư mục cần chép.";
        return;
      }
      if (!this.dest) {
        this.error = "Hãy chọn nơi chép đến.";
        return;
      }
      await this.refresh();
      if (!(await this.#settled())) return;
      if (edits !== this.#edits) {
        this.error ??= "Lựa chọn vừa thay đổi. Hãy xem lại rồi bấm Bắt đầu.";
        return;
      }
      const preview = this.preview as Preview | null;
      if (!preview) return;
      if (preview.conflicts) this.view = "conflict";
      else await this.#run("keepBoth");
    });
  }

  /** Đợi mọi thay đổi nguồn, đích xong; `false` nếu có cái bị lỗi, để người dùng xem lại. */
  async #settled() {
    while (this.#changes.size) {
      await Promise.all(this.#changes);
      if (this.error) return false;
    }
    return true;
  }

  choose(policy: ConflictPolicy) {
    return this.#once(() => this.#run(policy));
  }

  /** Xem trước lại từ đầu: đích có thể đã đổi, không được đè khi chưa hỏi. */
  retry() {
    this.view = "pick";
    return this.begin();
  }

  async cancel() {
    this.cancelling = true;
    await api.cancel();
  }

  back() {
    this.view = "pick";
  }

  reset() {
    this.view = "pick";
    this.sources = [];
    // Đọc lại đích để số chỗ trống đúng với hiện tại.
    if (this.dest) void this.setDest(this.dest.path);
  }

  #paths() {
    return this.sources.map((s) => s.path);
  }

  async #once(work: () => Promise<void>) {
    if (this.#busy) return;
    this.#busy = true;
    try {
      await work();
    } finally {
      this.#busy = false;
    }
  }

  async #run(conflict: ConflictPolicy) {
    this.progress = null;
    this.cancelling = false;
    this.error = null;
    this.view = "running";
    const request = {
      sources: this.#paths(),
      dest: this.dest!.path,
      options: { verify: this.verify, conflict },
    };
    try {
      this.report = await api.start(request, (p) => (this.progress = p));
      this.view = "result";
    } catch (e) {
      this.error = String(e);
      this.view = "pick";
    }
  }
}
