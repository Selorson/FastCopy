<script lang="ts">
  import type { ConflictPolicy } from "../lib/api";
  import { count } from "../lib/format";
  import { focus } from "../lib/focus";
  import type { JobStore } from "../lib/job.svelte";

  let { job }: { job: JobStore } = $props();

  const choices: [ConflictPolicy, string, string][] = [
    ["keepBoth", "Giữ cả hai", "File mới được thêm số vào tên, ví dụ “ảnh (2).jpg”. Không mất gì."],
    ["overwrite", "Ghi đè", "File ở đích được thay bằng file từ nguồn. Bản cũ ở đích sẽ mất."],
    ["skip", "Bỏ qua", "Không chép những file này, giữ nguyên bản đang có ở đích."],
  ];
</script>

<div class="wrap">
  <h1 tabindex="-1" {@attach focus}>
    {count(job.preview?.conflicts ?? 0)} file trùng tên nhưng khác với bản ở đích
  </h1>
  <p class="muted">Lựa chọn này áp dụng cho tất cả file trùng tên trong đợt này.</p>
  <div class="choices">
    {#each choices as [policy, title, text] (policy)}
      <button onclick={() => job.choose(policy)}>
        <strong>{title}</strong>
        <span class="muted">{text}</span>
      </button>
    {/each}
  </div>
  <button class="back" onclick={() => job.back()}>Quay lại</button>
</div>

<style>
  .wrap {
    margin: auto;
    width: min(100%, 560px);
    display: grid;
    gap: 8px;
  }
  .choices {
    display: grid;
    gap: 10px;
    margin: 16px 0;
  }
  .choices button {
    display: grid;
    gap: 2px;
    padding: 14px 18px;
    text-align: left;
    border-radius: var(--radius);
  }
  .choices button:hover {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  strong {
    font-size: 16px;
    font-weight: 600;
  }
  .back {
    justify-self: start;
  }
</style>
