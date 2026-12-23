<script lang="ts">
  import { bytes, count, eta, middle } from "../lib/format";
  import { focus } from "../lib/focus";
  import type { JobStore } from "../lib/job.svelte";

  interface Props {
    job: JobStore;
    askClose: boolean;
    onstay: () => void;
    onleave: () => void;
  }
  let { job, askClose, onstay, onleave }: Props = $props();

  const p = $derived(job.progress);
  // Làm tròn xuống: 100% chỉ hiện khi thật sự xong.
  const percent = $derived(p?.workTotal ? Math.floor((p.workDone / p.workTotal) * 100) : 0);
  const left = $derived(p ? (p.workTotal - p.workDone) / p.bytesPerSec : Infinity);
</script>

<div class="wrap">
  <h1 class="sr-only" tabindex="-1" {@attach focus}>Đang chép</h1>
  <div class="top">
    <span class="percent">{percent}%</span>
    <div class="side">
      <span>{p?.bytesPerSec ? `${bytes(p.bytesPerSec)}/s` : "Đang chuẩn bị"}</span>
      <span class="muted">{p ? eta(left) : ""}</span>
    </div>
  </div>
  <div
    class="bar"
    role="progressbar"
    aria-label="Tiến độ chép"
    aria-valuemin="0"
    aria-valuemax="100"
    aria-valuenow={percent}
  >
    <div style:transform="scaleX({p?.workTotal ? p.workDone / p.workTotal : 0})"></div>
  </div>
  <div class="line">
    <span title={p?.current}>{middle(p?.current ?? "", 60)}</span>
    <span class="muted nums">{p ? `${count(p.filesDone)} / ${count(p.filesTotal)} file` : ""}</span>
  </div>
  {#if job.verify}
    <p class="muted">Tốc độ và tiến độ tính cả phần đọc lại từ đĩa để kiểm tra.</p>
  {/if}

  {#if askClose}
    <div class="ask notice warn" role="alertdialog" aria-label="Đang chép dở" aria-describedby="ask">
      <p id="ask">Đang chép dở. Dừng lại và đóng app? File đã chép xong vẫn còn ở đích.</p>
      <div>
        <button {@attach focus} onclick={onstay}>Chép tiếp</button>
        <button onclick={onleave} disabled={job.cancelling}>Dừng và đóng</button>
      </div>
    </div>
  {:else}
    <button class="cancel" disabled={job.cancelling} onclick={() => job.cancel()}>
      {job.cancelling ? "Đang dừng…" : "Huỷ"}
    </button>
  {/if}
</div>

<style>
  .wrap {
    margin: auto;
    width: min(100%, 620px);
    display: grid;
    gap: 14px;
  }
  .top {
    display: flex;
    align-items: end;
    justify-content: space-between;
  }
  .percent {
    font: 600 44px/1 "Segoe UI Variable Display", "Segoe UI", sans-serif;
    font-variant-numeric: tabular-nums;
  }
  .side {
    display: grid;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .side span:first-child {
    font-size: 16px;
    font-weight: 600;
  }
  .bar {
    height: 10px;
    border-radius: 5px;
    overflow: hidden;
    background: var(--line);
  }
  .bar div {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
    transition: transform 120ms linear;
  }
  .line {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    min-height: 21px;
  }
  .line span:first-child {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .nums {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .cancel {
    justify-self: end;
    min-width: 96px;
  }
  .ask {
    display: grid;
    gap: 10px;
  }
  .ask div {
    display: flex;
    gap: 8px;
  }
  .ask button {
    color: var(--text);
  }
</style>
