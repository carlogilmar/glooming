<script lang="ts">
  // A note on a diagram gloom: your words beside the picture.
  //
  // No handles — a note explains, it is not a step, so nothing connects to it.
  // Drag its corner to give it the room it has in the picture; the text wraps
  // inside. Edited where it is, at its own size, so what you type wraps exactly
  // as it will on the canvas. Emptying it removes it: an empty note is not a note.
  import { onDestroy, untrack } from "svelte";
  import { NodeResizer, type NodeProps } from "@xyflow/svelte";
  import { useDiagram } from "$lib/diagramContext";

  let { id, data, selected, width }: NodeProps = $props();
  const d = $derived(data as { text?: string });
  const ctx = useDiagram();

  // A note that has never been written starts in the editor. Read once, on
  // mount: later changes to `data` are this component's own commits.
  const firstText = untrack(() => (data as { text?: string }).text ?? "");
  let editing = $state(!firstText);
  let draft = $state(firstText);
  // The first edit already began on mount; tell the canvas so undo waits for it.
  if (!firstText) ctx.editing(true);

  // Removed mid-edit (undo, a delete elsewhere): the canvas holds undo
  // snapshots while an edit is open, so it must hear that this one ended.
  onDestroy(() => {
    if (editing) ctx.editing(false);
  });

  function startEdit() {
    draft = d.text ?? "";
    editing = true;
    ctx.editing(true);
  }
  function finish(keep: boolean) {
    if (!editing) return;
    editing = false;
    ctx.editing(false);
    const text = keep ? draft.trim() : (d.text ?? "");
    if (!text) ctx.remove(id);
    else if (text !== d.text) ctx.setText(id, text);
  }
  function focusOnMount(el: HTMLTextAreaElement) {
    el.focus();
    el.select();
  }
</script>

<NodeResizer
  isVisible={selected && !editing}
  minWidth={110}
  minHeight={34}
  color="var(--read)"
  handleClass="resize"
  lineClass="resizeline"
  onResizeStart={() => ctx.editing(true)}
  onResizeEnd={() => ctx.editing(false)}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="note" class:sel={selected} class:sized={!!width} ondblclick={startEdit}>
  {#if selected && !editing}
    <div class="tools nodrag">
      <button onclick={startEdit}>✎ Edit</button>
      <button onclick={() => ctx.remove(id)}>Delete</button>
    </div>
  {/if}
  {#if editing}
    <textarea
      class="nodrag nopan nowheel"
      bind:value={draft}
      placeholder="A note beside the picture…"
      spellcheck="false"
      use:focusOnMount
      onkeydown={(e) => {
        e.stopPropagation();
        // ↵ commits; ⇧↵ is a new line; esc throws the edit away.
        if (e.key === "Enter" && !e.shiftKey) {
          e.preventDefault();
          finish(true);
        }
        if (e.key === "Escape") finish(false);
      }}
      onblur={() => finish(true)}
    ></textarea>
  {:else}
    {d.text}
  {/if}
</div>

<style>
  /* `max-content`, not `auto`: an absolutely placed box with width:auto shrinks
     to whatever is left of its container, and on a canvas that is its longest
     WORD — every unsized note became a one-word column (found in the mockup).
     max-content asks for one line, and max-width wraps it. */
  .note {
    position: relative;
    box-sizing: border-box;
    width: max-content;
    max-width: 240px;
    min-width: 110px;
    padding: 7px 10px 7px 11px;
    font-family: var(--serif);
    font-size: 13px;
    line-height: 1.45;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--doc-fg);
    background: color-mix(in srgb, var(--read) 8%, var(--doc-bg));
    border-left: 3px solid color-mix(in srgb, var(--read) 55%, transparent);
    border-radius: 3px;
    cursor: move;
  }
  /* A note you sized keeps that size; the text wraps inside it. */
  .note.sized {
    width: 100%;
    height: 100%;
    max-width: none;
    overflow: hidden;
  }
  .note.sel {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--read) 40%, transparent);
    overflow: visible;
  }
  textarea {
    display: block;
    box-sizing: border-box;
    width: max(100%, 200px);
    min-height: 60px;
    height: 100%;
    resize: none;
    font: inherit;
    line-height: inherit;
    color: inherit;
    background: transparent;
    border: 0;
    outline: none;
    padding: 0;
  }
  .tools {
    position: absolute;
    left: -3px;
    bottom: calc(100% + 7px);
    display: flex;
    gap: 4px;
    cursor: default;
  }
  .tools button {
    font: 10.5px var(--sans);
    background: var(--bg-raised);
    border: 1px solid var(--line);
    border-radius: 5px;
    padding: 1px 7px;
    color: var(--fg-dim);
    white-space: nowrap;
    cursor: pointer;
  }
  .tools button:hover {
    color: var(--fg);
  }
  :global(.svelte-flow__resize-control.resize) {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    background: var(--read);
    border: 1px solid var(--code-bg);
  }
  :global(.svelte-flow__resize-control.resizeline) {
    border-color: color-mix(in srgb, var(--read) 45%, transparent);
  }
</style>
