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
  #scan = 0;
  #busy = false;
  #policy: ConflictPolicy = "keepBoth";

  get scanning() {
    return this.#preparing || this.#pending > 0;
  }

  addSources(paths: string[]) {
    return this.#change(() => this.#addSources(paths));
  }

  setDest(path: string) {
    return this.#change(() => this.#setDest(path));
  }

  async #change(work: () => Promise<void>) {
    this.#pending++;
    const done = work().finally(() => {
      this.#pending--;
      this.#changes.delete(done);
    });
    this.#changes.add(done);
    return done;
  }

  async #addSources(paths: string[]) {
    const failed: string[] = [];
    for (const path of paths) {
      try {
        const info = await api.pathInfo(path);
        const same = (s: PathInfo) => s.path.toLowerCase() === info.path.toLowerCase();
        if (!this.sources.some(same)) this.sources = [...this.sources, info];
      } catch (e) {
        failed.push(`${path}: ${e}`);
      }
    }
    await this.refresh();
    if (failed.length) this.error = failed.join("\n");
  }

  removeSource(path: string) {
    this.sources = this.sources.filter((s) => s.path !== path);
    void this.refresh();
  }

  async #setDest(path: string) {
    try {
      const info = await api.pathInfo(path);
      if (!info.isDir) {
        this.error = "Nơi chép đến phải là thư mục hoặc ổ đĩa.";
        return;
      }
      this.dest = info;
    } catch (e) {
      this.error = `${path}: ${e}`;
      return;
    }
    await this.refresh();
  }

  /** Quét lại; chỉ nhận kết quả của lần gọi mới nhất. */
  async refresh() {
    const id = ++this.#scan;
    this.preview = null;
    this.error = null;
    this.#preparing = this.sources.length > 0 && this.dest !== null;
    if (!this.#preparing) return;
    try {
      const p = await api.prepare(this.#paths(), this.dest!.path);
      if (id !== this.#scan) return;
      if (p.problem) this.error = p.problem;
      else this.preview = p;
    } catch (e) {
      if (id === this.#scan) this.error = String(e);
    } finally {
      if (id === this.#scan) this.#preparing = false;
    }
  }

  begin() {
    return this.#once(async () => {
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

  retry() {
    return this.#once(() => this.#run(this.#policy));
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
    this.#policy = conflict;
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
