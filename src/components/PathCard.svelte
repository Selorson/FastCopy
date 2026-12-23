<script lang="ts">
  import type { Snippet } from "svelte";
  import type { PathInfo } from "../lib/api";
  import { diskLine, middle } from "../lib/format";

  interface Props {
    title: string;
    hint: string;
    items: PathInfo[];
    hot: boolean;
    summary?: string;
    onremove?: (path: string) => void;
    actions: Snippet;
    element?: HTMLElement;
  }
  let {
    title, hint, items, hot, summary = "", onremove, actions, element = $bindable(),
  }: Props = $props();
</script>

<section class={{ hot, empty: !items.length }} bind:this={element} aria-label={title}>
  <h2>{title}</h2>
  {#if items.length}
    <ul>
      {#each items as item (item.path)}
        <li>
          <div class="text">
            <span class="path" title={item.path}>{middle(item.path, 40)}</span>
            <span class="muted">{diskLine(item.disk)}</span>
          </div>
          {#if onremove}
            <button aria-label="Bỏ {item.path}" title="Bỏ" onclick={() => onremove(item.path)}>
              <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
              </svg>
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <div class="hint muted">
      <svg viewBox="0 0 32 32" width="36" height="36" aria-hidden="true">
        <path d="M16 5v14M10.5 13.5L16 19l5.5-5.5M5 20v5a2 2 0 002 2h18a2 2 0 002-2v-5" />
      </svg>
      <p>{hint}</p>
    </div>
  {/if}
  {#if summary}<p class="summary">{summary}</p>{/if}
  <div class="actions">{@render actions()}</div>
</section>

<style>
  section {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 20px;
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: var(--radius);
    transition:
      border-color 120ms,
      background-color 120ms;
  }
  section.empty {
    border-style: dashed;
    border-color: var(--control);
  }
  section.hot {
    border-color: var(--accent);
    background: var(--accent-soft);
    box-shadow: 0 0 0 1px var(--accent);
  }
  h2 {
    font-size: 14px;
    font-weight: 600;
    color: var(--muted);
  }
  ul,
  .hint {
    flex: 1;
    min-height: 0;
  }
  ul {
    overflow-y: auto;
    margin: 0 -8px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
  }
  .hint {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 12px;
    text-align: center;
    text-wrap: balance;
    max-width: 30ch;
    margin: 0 auto;
  }
  .hint svg {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: grid;
  }
  .path {
    font-size: 16px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  li button {
    min-height: 28px;
    width: 28px;
    padding: 0;
    display: grid;
    place-items: center;
    border-color: transparent;
    background: none;
    color: var(--muted);
  }
  li button:hover {
    color: var(--text);
  }
  .summary {
    font-variant-numeric: tabular-nums;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
</style>
