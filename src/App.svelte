<script lang="ts">
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { getCurrentWindow, ProgressBarStatus } from "@tauri-apps/api/window";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import ConflictChoice from "./components/ConflictChoice.svelte";
  import PathCard from "./components/PathCard.svelte";
  import Result from "./components/Result.svelte";
  import Running from "./components/Running.svelte";
  import { describe } from "./lib/format";
  import { JobStore, type View } from "./lib/job.svelte";

  let { job = new JobStore() }: { job?: JobStore } = $props();

  let destCard = $state<HTMLElement>();
  let hot = $state<"from" | "to" | null>(null);
  let askClose = $state(false);
  let leaving = $state(false);

  const summary = $derived(
    job.scanning ? "Đang quét…" : job.preview ? describe(job.preview) : "",
  );

  const spoken: Record<View, string> = {
    pick: "",
    conflict: "Có file trùng tên, cần chọn cách xử lý.",
    running: "Đang chép.",
    result: "Đã dừng chép, xem kết quả.",
  };

  // Toạ độ kéo thả là pixel vật lý, còn khung thẻ tính theo pixel CSS.
  function zone(at: { x: number; y: number }): "from" | "to" {
    const r = destCard!.getBoundingClientRect();
    const [x, y] = [at.x / devicePixelRatio, at.y / devicePixelRatio];
    return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom ? "to" : "from";
  }

  function drop(where: "from" | "to", paths: string[]) {
    if (where === "from") return job.addSources(paths);
    if (paths.length === 1) return job.setDest(paths[0]);
    job.error = "Nơi chép đến chỉ nhận một thư mục.";
  }

  onMount(() => {
    const listening = [
      getCurrentWebview().onDragDropEvent(({ payload }) => {
        const where =
          job.view === "pick" && payload.type !== "leave" ? zone(payload.position) : null;
        hot = payload.type === "drop" ? null : where;
        if (payload.type === "drop" && where) void drop(where, payload.paths);
      }),
      getCurrentWindow().onCloseRequested((event) => {
        if (job.view !== "running") return;
        event.preventDefault();
        askClose = true;
      }),
    ];
    return () => listening.forEach((l) => void l.then((stop) => stop()));
  });

  $effect(() => {
    if (job.view === "running") return;
    askClose = false;
    if (leaving) void getCurrentWindow().destroy();
  });

  const percent = $derived(
    job.view === "running" && job.progress?.workTotal
      ? Math.floor((job.progress.workDone / job.progress.workTotal) * 100)
      : null,
  );
  $effect(() => {
    void getCurrentWindow().setProgressBar(
      percent === null
        ? { status: ProgressBarStatus.None }
        : { status: ProgressBarStatus.Normal, progress: percent },
    );
  });

  async function pick(directory: boolean, title: string) {
    const picked = await open({ directory, multiple: true, title });
    if (picked) await job.addSources(picked);
  }
  async function pickDest() {
    const picked = await open({ directory: true, title: "Chọn nơi chép đến" });
    if (picked) await job.setDest(picked);
  }

  // Tải lại trang làm mất đợt đang chép; menu chuột phải của WebView cũng có nút này.
  function blockReload(e: KeyboardEvent) {
    if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault();
  }

  function leave() {
    leaving = true;
    void job.cancel();
  }
</script>

<svelte:window oncontextmenu={(e) => e.preventDefault()} onkeydown={blockReload} />

<main>
  <p class="sr-only" aria-live="polite">{spoken[job.view]}</p>
  {#if job.view === "pick"}
    <h1 class="sr-only">Chép dữ liệu</h1>
    <div class="cards">
      <PathCard
        title="Từ"
        hint="Kéo file, thư mục hoặc cả ổ đĩa vào đây"
        items={job.sources}
        hot={hot === "from"}
        {summary}
        onremove={(path) => job.removeSource(path)}
      >
        {#snippet actions()}
          <button onclick={() => pick(true, "Chọn thư mục cần chép")}>Chọn thư mục</button>
          <button onclick={() => pick(false, "Chọn file cần chép")}>Chọn file</button>
        {/snippet}
      </PathCard>
      <svg class="arrow" viewBox="0 0 24 24" width="28" height="28" aria-hidden="true">
        <path d="M4 12h15M13 6l6 6-6 6" />
      </svg>
      <PathCard
        title="Đến"
        hint="Kéo thư mục hoặc ổ đĩa đích vào đây"
        items={job.dest ? [job.dest] : []}
        hot={hot === "to"}
        bind:element={destCard}
      >
        {#snippet actions()}
          <button onclick={pickDest}>Chọn thư mục</button>
        {/snippet}
      </PathCard>
    </div>
    <div role="alert">
      {#if job.error}<p class="notice">{job.error}</p>{/if}
    </div>
    <footer>
      <label>
        <input type="checkbox" bind:checked={job.verify} />
        <span>
          Kiểm tra lại từ đĩa sau khi chép
          <small class="muted">
            {job.verify ? "Lâu hơn, nhưng chắc chắn dữ liệu đã nằm đúng ở đích." : "Nhanh hơn, nhưng không phát hiện được lỗi ghi của ổ đích."}
          </small>
        </span>
      </label>
      <button class="primary" onclick={() => job.begin()}>Bắt đầu</button>
    </footer>
  {:else if job.view === "conflict"}
    <ConflictChoice {job} />
  {:else if job.view === "running"}
    <Running {job} {askClose} onstay={() => (askClose = false)} onleave={leave} />
  {:else if job.report}
    <Result {job} report={job.report} />
  {/if}
</main>

<style>
  main {
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 24px;
  }
  .cards {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: stretch;
    gap: 14px;
  }
  .arrow {
    flex: none;
    align-self: center;
    fill: none;
    stroke: var(--accent);
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
  }
  label {
    display: flex;
    align-items: start;
    gap: 10px;
  }
  input {
    width: 18px;
    height: 18px;
    margin: 2px 0 0;
    flex: none;
    accent-color: var(--accent);
  }
  small {
    display: block;
    font-size: 13px;
  }
</style>
