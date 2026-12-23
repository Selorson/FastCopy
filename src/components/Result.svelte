<script lang="ts">
  import type { Report } from "../lib/api";
  import { bytes, conclude, count, took } from "../lib/format";
  import { focus } from "../lib/focus";
  import type { JobStore } from "../lib/job.svelte";

  let { job, report }: { job: JobStore; report: Report } = $props();

  const result = $derived(conclude(report));
  const finished = $derived(report.status.kind === "done" && !report.errors.length);
  const facts = $derived(
    [
      ["Đã chép", report.copied && `${count(report.copied)} file, ${bytes(report.bytes)}`],
      ["Thời gian", report.copied && took(report.elapsedMs)],
      ["Đã có sẵn ở đích", report.identical && `${count(report.identical)} file (cùng dung lượng và giờ sửa)`],
      ["Bỏ qua vì trùng tên", report.skippedConflicts && `${count(report.skippedConflicts)} file`],
    ].filter((f): f is [string, string] => Boolean(f[1])),
  );
</script>

<div class="wrap">
  <div class="head">
    <svg class={result[0]} viewBox="0 0 40 40" width="40" height="40" aria-hidden="true">
      <circle cx="20" cy="20" r="20" />
      {#if result[0] === "ok"}
        <path d="M12 20.5l5.5 5.5L28 15" />
      {:else}
        <path d="M20 11v11M20 28.5v.5" />
      {/if}
    </svg>
    <h1 tabindex="-1" {@attach focus}>{result[1]}</h1>
  </div>

  {#if facts.length}
    <dl>
      {#each facts as [name, value] (name)}
        <dt class="muted">{name}</dt>
        <dd>{value}</dd>
      {/each}
    </dl>
  {/if}

  {#if report.copied && !report.verified}
    <p class="notice warn">Phần kiểm tra đang tắt nên dữ liệu chưa được đọc lại từ đĩa.</p>
  {/if}
  {#if report.ejectHint}
    <p class="notice warn">Đích là ổ USB. Hãy bấm Eject trong Windows trước khi rút.</p>
  {/if}

  {#if report.errors.length}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <ul class="list bad" tabindex="0" aria-label="Danh sách lỗi">
      {#each report.errors as e, i (i)}
        <li><span>{e.path}</span><strong>{e.message}</strong></li>
      {/each}
    </ul>
  {/if}
  {#if report.ignored.length}
    <details>
      <summary>{count(report.ignored.length)} mục không chép (lối tắt hệ thống, file dở)</summary>
      <ul class="list">
        {#each report.ignored as path, i (i)}<li><span>{path}</span></li>{/each}
      </ul>
    </details>
  {/if}

  <div class="actions">
    {#if finished}
      <button class="primary" onclick={() => job.reset()}>Chép tiếp</button>
    {:else}
      <button class="primary" onclick={() => job.retry()}>Chạy lại</button>
      <button onclick={() => job.reset()}>Chép tiếp thứ khác</button>
    {/if}
  </div>
</div>

<style>
  .wrap {
    margin: auto;
    width: min(100%, 640px);
    max-height: 100%;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  svg {
    flex: none;
  }
  svg path {
    fill: none;
    stroke: currentColor;
    stroke-width: 3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .ok {
    color: var(--accent);
    fill: var(--accent-soft);
  }
  .warn {
    color: var(--warn);
    fill: var(--warn-soft);
  }
  .bad {
    color: var(--bad);
    fill: var(--bad-soft);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px 20px;
    font-variant-numeric: tabular-nums;
  }
  .list {
    flex: 0 1 auto;
    min-height: 72px;
    max-height: 220px;
    overflow-y: auto;
    padding: 6px 14px;
    border-radius: 8px;
    background: var(--card);
    user-select: text;
  }
  .list.bad {
    color: var(--text);
    background: var(--bad-soft);
  }
  li {
    display: grid;
    padding: 6px 0;
    overflow-wrap: anywhere;
  }
  li strong {
    font-weight: 600;
    color: var(--bad);
  }
  summary {
    color: var(--muted);
    margin-bottom: 6px;
  }
  .actions {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .actions button:not(.primary) {
    min-height: 42px;
  }
</style>
