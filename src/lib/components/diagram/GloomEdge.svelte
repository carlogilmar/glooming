<script lang="ts">
  // A line on a diagram gloom. A drawing with words on it — NOT a reference:
  // only nodes point at code, and selecting a line leaves the code pane alone.
  //
  // One style for every line. A first cut drew a call the code really makes solid
  // and anything else dashed; in use the difference needed explaining, so it
  // went (`mockup/diagrams.html`).
  //
  // Lines flow ON FOCUS: the ones touching the node you hover or select carry a
  // short run from top to bottom, in the direction you drew them; the rest hold
  // still. A whole canvas moving says nothing about where to look, and the app's
  // budget for ambient motion is spent.
  import { onDestroy } from "svelte";
  import { EdgeLabel, getBezierPath, useNodes, type EdgeProps } from "@xyflow/svelte";
  import { useDiagram } from "$lib/diagramContext";

  let {
    id,
    source,
    target,
    sourceX,
    sourceY,
    targetX,
    targetY,
    sourcePosition,
    targetPosition,
    label,
    selected,
    markerEnd,
  }: EdgeProps = $props();

  const ctx = useDiagram();
  const nodes = useNodes();

  const geo = $derived(
    getBezierPath({ sourceX, sourceY, sourcePosition, targetX, targetY, targetPosition }),
  );
  const path = $derived(geo[0]);

  /** Touching what you are looking at: the hovered node, a selected node, or this line. */
  const near = $derived(
    !!selected ||
      ctx.hovered === source ||
      ctx.hovered === target ||
      nodes.current.some((n) => n.selected && (n.id === source || n.id === target)),
  );

  const text = $derived(typeof label === "string" ? label : "");
  let editing = $state(false);
  let draft = $state("");
  // Removed mid-edit (undo, a delete elsewhere): the canvas holds undo
  // snapshots while an edit is open, so it must hear that this one ended.
  onDestroy(() => {
    if (editing) ctx.editing(false);
  });

  function startEdit() {
    draft = text;
    editing = true;
    ctx.editing(true);
  }
  function finish(keep: boolean) {
    if (!editing) return;
    editing = false;
    ctx.editing(false);
    if (keep && draft.trim() !== text) ctx.setLabel(id, draft.trim());
  }
  function focusOnMount(el: HTMLInputElement) {
    el.focus();
    el.select();
  }
</script>

<path class="line" class:near class:sel={selected} d={path} marker-end={markerEnd} />
{#if near}
  <!-- pathLength="1" keeps one speed whatever the line's real length. -->
  <path class="flow" d={path} pathLength="1" />
{/if}
<!-- The hit area, wide enough to click; double-clicking it writes on the line. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<path class="hit" d={path} ondblclick={startEdit} />

{#if editing || text || selected}
  <EdgeLabel x={geo[1]} y={geo[2]} selectEdgeOnClick>
    {#if editing}
      <input
        class="edit nodrag nopan"
        bind:value={draft}
        placeholder="What happens along this line…"
        spellcheck="false"
        use:focusOnMount
        onkeydown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") finish(true);
          if (e.key === "Escape") finish(false);
        }}
        onblur={() => finish(true)}
      />
    {:else}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <span class="words" class:hint={!text} class:sel={selected} ondblclick={startEdit}>
        {text || "double-click to write here"}
      </span>
    {/if}
  </EdgeLabel>
{/if}

<style>
  .line {
    fill: none;
    stroke: var(--fg-faint);
    stroke-width: 1.5;
    transition: stroke 0.15s ease;
  }
  .line.near {
    stroke: color-mix(in srgb, var(--accent) 70%, var(--fg-faint));
  }
  .line.sel {
    stroke: var(--accent);
    stroke-width: 2.2;
  }
  .hit {
    fill: none;
    stroke: transparent;
    stroke-width: 16;
    cursor: pointer;
  }
  /* A short bright run, travelling from the line's start to its end. */
  .flow {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-dasharray: 0.12 0.88;
    stroke-dashoffset: 1;
    opacity: 0.85;
    pointer-events: none;
    animation: flow var(--slow) linear infinite;
  }
  @keyframes flow {
    to {
      stroke-dashoffset: 0;
    }
  }
  /* Plain words: no box, no chip — a reference is a node's job. The canvas's
     own colour behind them is a halo, so the line stops at the words rather
     than running through them. */
  .words {
    display: inline-block;
    font: 11px/1.3 var(--sans);
    color: var(--fg-dim);
    background: var(--code-bg);
    padding: 1px 4px;
    border-radius: 3px;
    white-space: nowrap;
    cursor: pointer;
  }
  .words.sel {
    color: var(--accent);
  }
  .words.hint {
    color: var(--fg-faint);
    font-style: italic;
  }
  .edit {
    min-width: 200px;
    font: 11.5px var(--sans);
    padding: 3px 6px;
    border: 1px solid var(--accent);
    border-radius: 5px;
    background: var(--code-bg);
    color: var(--fg);
    outline: none;
  }
  @media (prefers-reduced-motion: reduce) {
    /* The meaning survives: direction is carried by the arrowheads and the line
       is still lit; nothing travels. */
    .flow {
      animation: none;
      opacity: 0;
    }
    .line {
      transition: none;
    }
  }
</style>
