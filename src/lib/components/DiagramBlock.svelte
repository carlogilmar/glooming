<script lang="ts">
  // A diagram inside a note — the diagram gloom's canvas, as a block among the
  // prose, references and queries. Stored as a ```diagram fence holding the
  // canvas JSON, so the markdown is still the data.
  //
  // In the note it is a fixed 420px to read; **Open** lays it over the window
  // as a workspace to build in — the whole window, a title, the canvas behaving
  // as a full canvas (the wheel pans, nothing scrolls under it). One canvas at a
  // time: the block's own steps aside while the workspace is open and comes back
  // with whatever was built there, so the two can never disagree.
  //
  // Mounted by DocPane into the rendered note, and moved, not remounted, when
  // the note re-renders (see `placeQueries`). The canvas reports every frame of a
  // drag; the note is told once the canvas is still, because each report
  // rewrites the markdown and re-renders the whole note.
  import { onDestroy, tick, untrack } from "svelte";
  import DiagramCanvas from "$lib/components/diagram/DiagramCanvas.svelte";
  import type { IndexedModule, ReadingFile } from "$lib/ipc";

  let {
    json,
    title = "",
    files,
    known,
    labels,
    index,
    current,
    onchange,
    onremove,
    onshowfile,
    onneed,
  }: {
    json: string;
    /** The gloom's name, for the workspace's header. */
    title?: string;
    files: ReadingFile[];
    known: string[];
    labels: Map<string, string>;
    index: IndexedModule[];
    current: string | null;
    onchange: (json: string) => void;
    onremove: () => void;
    onshowfile?: (path: string) => Promise<void> | void;
    onneed?: (path: string) => void;
  } = $props();

  /** What the canvas holds now — where the next canvas to mount starts from. */
  let latest = $state(untrack(() => json));
  let open = $state(false);
  let canvas = $state<ReturnType<typeof DiagramCanvas> | null>(null);

  // Plain: only the debounce reads them.
  let pending: string | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  function changed(next: string) {
    latest = next;
    pending = next;
    clearTimeout(timer);
    timer = setTimeout(flush, 500);
  }
  function flush() {
    if (pending === null) return;
    const j = pending;
    pending = null;
    onchange(j);
  }
  onDestroy(flush);

  async function show(on: boolean) {
    flush();
    open = on;
    await tick();
  }

  /** A reference from the code pane's selection — *Add to "…"*. */
  export function addRef(ref: string) {
    canvas?.addRef(ref);
  }

  // The workspace sits on <body>: anything positioned inside the note is clipped
  // and transformed by the note around it, and a window-sized overlay must not be.
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  function onKey(e: KeyboardEvent) {
    if (!open || e.key !== "Escape") return;
    // esc in a node's caption or a line's label is the edit's own.
    if ((e.target as HTMLElement | null)?.closest("input, textarea, [contenteditable]")) return;
    e.preventDefault();
    void show(false);
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="gdb">
  <div class="bar">
    <svg viewBox="0 0 16 12" aria-hidden="true">
      <rect x="5" y=".75" width="6" height="3.5" rx="1" /><rect x=".75" y="7.75" width="6" height="3.5" rx="1" />
      <rect x="9.25" y="7.75" width="6" height="3.5" rx="1" /><path d="M8 4.25 L3.75 7.75 M8 4.25 L12.25 7.75" />
    </svg>
    <span class="w">Diagram</span>
    <span class="hint">click in to pan and zoom · double-click to add</span>
    <span class="sp"></span>
    <button onclick={() => show(true)} title="Open it to build in, over the whole window">⤢ Open</button>
    <button class="x" onclick={onremove} title="Remove this diagram">×</button>
  </div>
  <div class="body">
    {#if open}
      <!-- Being built in the workspace: the note shows where it is. -->
      <button class="away" onclick={() => show(false)}>Open in the workspace — <b>esc</b> or click to bring it back</button>
    {:else}
      <DiagramCanvas
        bind:this={canvas}
        diagram={latest}
        {files}
        {known}
        {labels}
        {index}
        {current}
        inline
        onchange={changed}
        {onshowfile}
        {onneed}
      />
    {/if}
  </div>
</div>

{#if open}
  <div class="ws" use:portal role="dialog" aria-label="Diagram workspace">
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scrim" onclick={() => show(false)}></div>
    <div class="panel">
      <header>
        <svg viewBox="0 0 16 12" aria-hidden="true">
          <rect x="5" y=".75" width="6" height="3.5" rx="1" /><rect x=".75" y="7.75" width="6" height="3.5" rx="1" />
          <rect x="9.25" y="7.75" width="6" height="3.5" rx="1" /><path d="M8 4.25 L3.75 7.75 M8 4.25 L12.25 7.75" />
        </svg>
        <span class="t">{title || "Diagram"}</span>
        <span class="hint">double-click to add a node · drag from ● to connect · ⌘Z undo · wheel pans, pinch zooms</span>
        <span class="sp"></span>
        <button onclick={() => show(false)} title="Back to the note (esc)">Done <kbd>esc</kbd></button>
      </header>
      <div class="stage">
        <DiagramCanvas
          bind:this={canvas}
          diagram={latest}
          {files}
          {known}
          {labels}
          {index}
          {current}
          onchange={changed}
          {onshowfile}
          {onneed}
        />
      </div>
    </div>
  </div>
{/if}

<style>
  .gdb {
    margin: 6px 0 14px;
    border: 1px solid var(--doc-line);
    border-radius: 10px;
    overflow: hidden;
    background: var(--code-bg);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px 5px 10px;
    border-bottom: 1px solid var(--line-soft);
    background: var(--bg-raised);
    font-size: 11px;
    color: var(--fg-faint);
  }
  svg {
    width: 14px;
    height: 11px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
  }
  .w {
    font-weight: 600;
    color: var(--fg-dim);
  }
  .hint {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .sp {
    flex: 1;
  }
  .bar button,
  header button {
    flex: none;
    padding: 2px 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg-dim);
    font-size: 11px;
    cursor: pointer;
  }
  .bar button:hover,
  header button:hover {
    color: var(--fg);
    border-color: var(--fg-faint);
  }
  .bar .x {
    border-color: transparent;
    background: transparent;
    opacity: 0;
  }
  .gdb:hover .x,
  .bar .x:focus-visible {
    opacity: 1;
  }
  .body {
    display: flex;
    height: 420px;
  }
  .away {
    flex: 1;
    border: 0;
    background: repeating-linear-gradient(
      -45deg,
      transparent 0 8px,
      color-mix(in srgb, var(--fg-faint) 7%, transparent) 8px 9px
    );
    color: var(--fg-faint);
    font-size: 12px;
    cursor: pointer;
  }

  /* The workspace: the whole window, a frame with a title, the canvas in it. */
  /* Centred, with the window showing round it — big enough to build in, not a
     takeover: it was edge to edge less 28px, and read as a second app. */
  .ws {
    position: fixed;
    inset: 0;
    z-index: 70;
    display: grid;
    place-items: center;
    padding: 24px;
  }
  .scrim {
    position: absolute;
    inset: 0;
    background: rgba(10, 14, 18, 0.46);
  }
  .panel {
    position: relative;
    width: min(1080px, 82vw);
    height: min(720px, 78vh);
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow: hidden;
    border-radius: 12px;
    background: var(--code-bg);
    box-shadow: 0 30px 80px rgba(10, 12, 16, 0.4);
  }
  header {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    background: var(--gloom-bg);
    color: var(--gloom-ink);
    font-size: 11.5px;
  }
  header .t {
    font-family: var(--serif);
    font-size: 16px;
    white-space: nowrap;
  }
  header .hint {
    color: var(--gloom-dim);
  }
  header button {
    background: transparent;
    color: var(--gloom-ink);
    border-color: color-mix(in srgb, var(--gloom-ink) 30%, transparent);
  }
  header button:hover {
    color: var(--gloom-ink);
    border-color: var(--gloom-ink);
  }
  kbd {
    margin-left: 4px;
    font: 10px var(--mono);
    opacity: 0.7;
  }
  .stage {
    flex: 1;
    min-height: 0;
    display: flex;
  }
</style>
