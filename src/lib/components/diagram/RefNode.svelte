<script lang="ts">
  // A node on a diagram gloom: a reference wearing a box.
  //
  // Everything it shows is resolved now, against the live code, by the same
  // resolver a chip in prose uses — so a function that moved is followed, and one
  // that is gone strikes the node through. Clicking it (handled by the canvas)
  // selects the code exactly as a chip does.
  //
  // Every node starts plain; colour is a mark you choose from the toolbar, never
  // a kind you are given.
  import { onDestroy } from "svelte";
  import { Handle, Position, type NodeProps } from "@xyflow/svelte";
  import { useDiagram } from "$lib/diagramContext";
  import { TONES, type Tone } from "$lib/diagram";

  let { id, data, selected }: NodeProps = $props();
  const d = $derived(data as { ref: string; text?: string; tone?: Tone });
  const ctx = useDiagram();

  const view = $derived(ctx.view(d.ref));
  const r = $derived(view.resolution);

  /** The module as written, cut at the function name. */
  const parts = $derived.by(() => {
    const m = /^(.*?)\.([a-z_][A-Za-z0-9_]*[!?]?)((?:\/\d+)?)((?::\d+(?:-\d+)?)?)$/.exec(d.ref);
    return m ? { module: m[1], name: m[2], arity: m[3], lines: m[4] } : { module: d.ref, name: "", arity: "", lines: "" };
  });

  const status = $derived(
    r === "dangling"
      ? "broken"
      : r && typeof r === "object" && "ambiguous" in r
        ? "ambiguous"
        : r
          ? r.module
            ? "module"
            : "fn"
          : view.pending
            ? "pending"
            : "outside",
  );
  const ref = $derived(r && typeof r === "object" && !("ambiguous" in r) ? r : null);
  /** Shortest unique name, from the resolver's label: `Billing.charge/2` → `Billing`. */
  const modLabel = $derived(
    ref ? (ref.module ? ref.label : ref.label.slice(0, ref.label.length - parts.name.length - parts.arity.length - parts.lines.length - 1)) : (parts.module.split(".").pop() ?? parts.module),
  );

  /**
   * What the node points at, which decides its shape — never its colour,
   * because colour is the mark you choose (and blue means selected, amber
   * gone). A module wears a folder tab; a function is the plain box; lines
   * carry the code itself, live, since "lines 5–9" alone says nothing.
   */
  const kind = $derived<"module" | "fn" | "lines">(
    !parts.name ? "module" : parts.lines ? "lines" : "fn",
  );
  const excerpt = $derived(
    kind === "lines" && ref ? ctx.excerpt(ref.path, ref.start, ref.end) : { lines: [], more: 0 },
  );
  /** File lines, as the code pane numbers them: `L34–38`. */
  const span = $derived(
    ref ? (ref.start === ref.end ? `L${ref.start}` : `L${ref.start}–${ref.end}`) : parts.lines.slice(1),
  );

  let editing = $state(false);
  let draft = $state("");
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
    if (keep) ctx.setText(id, draft.trim());
  }
  function focusOnMount(el: HTMLInputElement) {
    el.focus();
    el.select();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="node {status} k-{kind}"
  class:sel={selected}
  class:toned={!!d.tone}
  class:current={ctx.isCurrent(d.ref)}
  class:linksrc={ctx.linking === id}
  class:linkable={!!ctx.linking && ctx.linking !== id}
  style:--tone={d.tone ? `var(--${d.tone === "at" ? "syn-at" : d.tone})` : null}
  ondblclick={startEdit}
>
  {#if selected && !editing}
    <!-- nodrag: a press on the toolbar is a click, never the start of a drag. -->
    <div class="tools nodrag">
      <button onclick={startEdit}>✎ {d.text ? "Caption" : "Add a caption"}</button>
      <span class="sws">
        <button class="sw none" class:on={!d.tone} title="No mark" aria-label="No mark" onclick={() => ctx.setTone(id, undefined)}></button>
        {#each TONES as t (t)}
          <button
            class="sw"
            class:on={d.tone === t}
            style:--tone="var(--{t === 'at' ? 'syn-at' : t})"
            aria-label="Mark"
            onclick={() => ctx.setTone(id, t)}
          ></button>
        {/each}
      </span>
      <button onclick={() => ctx.startLink(id)} title="Then click the node it leads to">Connect ↓</button>
      <button onclick={() => ctx.remove(id)}>Delete</button>
    </div>
  {/if}

  <!-- A line can END here, never start: lines are drawn top to bottom. It was
       `isConnectable={false}`, which refused every connection, silently. -->
  <Handle type="target" position={Position.Top} isConnectableStart={false} class="h in" />

  <div class="head">
    <span class="ico" title={kind === "module" ? "A module" : kind === "lines" ? "Lines in a function" : "A function"}>
      {#if kind === "module"}
        <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M1.5 3.5h3l1-1.5h5v8h-9z" /></svg>
      {:else if kind === "lines"}
        <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2 3h8M2 6h6M2 9h7" /></svg>
      {:else}
        <span class="f" aria-hidden="true">ƒ</span>
      {/if}
    </span>
    {#if kind === "module"}
      <span class="kicker">module</span>
    {:else}
      <span class="mod">{modLabel}</span>
    {/if}
    {#if kind === "lines"}<span class="range">{span}</span>{/if}
  </div>
  <div class="fn">
    {#if kind === "module"}
      {ref?.label ?? parts.module}
    {:else}
      {parts.name}{#if parts.arity}<small>{parts.arity}</small>{/if}
    {/if}
  </div>
  {#if excerpt.lines.length}
    <!-- The lines themselves, read from disk now — a lines node is recognised
         by its code, not by its numbers. -->
    <div class="excerpt">
      {#each excerpt.lines as l (l.n)}
        <div class="xl"><i>{l.n}</i><span>{l.text || " "}</span></div>
      {/each}
      {#if excerpt.more}<div class="xmore">+{excerpt.more} more</div>{/if}
    </div>
  {/if}

  {#if editing}
    <input
      class="capedit nodrag nopan"
      bind:value={draft}
      placeholder="Why this node is here…"
      spellcheck="false"
      use:focusOnMount
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(true);
        if (e.key === "Escape") finish(false);
      }}
      onblur={() => finish(true)}
    />
  {:else if d.text}
    <div class="cap">{d.text}</div>
  {/if}

  <div class="where">
    {#if status === "broken"}
      gone from the code
    {:else if status === "ambiguous"}
      names {(r as { candidates: string[] }).candidates.length} modules — write the full name
    {:else if status === "pending"}
      reading…
    {:else if status === "outside"}
      not in this project
    {:else if ref}
      {ref.filename}{ref.module ? "" : kind === "lines" ? "" : `:${ref.start}`}
    {/if}
  </div>

  <Handle type="source" position={Position.Bottom} class="h out" />
</div>

<style>
  .node {
    position: relative;
    width: 200px;
    padding: 8px 11px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--code-bg);
    color: var(--fg);
    box-shadow: 0 1px 2px color-mix(in srgb, var(--fg) 6%, transparent);
    cursor: pointer;
    transition:
      border-color 0.15s ease,
      box-shadow 0.15s ease;
  }
  .node:hover {
    border-color: color-mix(in srgb, var(--accent) 55%, var(--line));
  }
  .head {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }
  .ico {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 13px;
    height: 13px;
    color: var(--fg-faint);
  }
  .ico svg {
    width: 12px;
    height: 12px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .ico .f {
    font: italic 600 12px/1 var(--serif);
  }
  .mod {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: 10px;
    color: var(--syn-mod);
  }
  .range {
    flex: none;
    margin-left: auto;
    font: 9.5px var(--mono);
    color: var(--fg-dim);
    background: var(--bg-inset);
    border: 1px solid var(--line-soft);
    border-radius: 4px;
    padding: 0 4px;
  }

  /* A module wears a folder tab: the box is a container, not a step. The tab
     takes the node's own border and fill, so a mark or a selection reaches it. */
  .k-module::before {
    content: "";
    position: absolute;
    left: 10px;
    top: -6px;
    width: 44px;
    height: 6px;
    border: inherit;
    border-bottom: 0;
    border-radius: 4px 4px 0 0;
    background: inherit;
  }

  /* Lines carry their code — a little wider, so a line of Elixir has room. */
  .k-lines {
    width: 240px;
  }
  .excerpt {
    margin-top: 5px;
    padding: 3px 0;
    background: var(--bg-inset);
    border: 1px solid var(--line-soft);
    border-radius: 4px;
    font: 10px/1.5 var(--mono);
    color: var(--fg-dim);
    overflow: hidden;
  }
  .xl {
    display: flex;
    white-space: pre;
  }
  .xl i {
    flex: none;
    width: 26px;
    padding-right: 6px;
    text-align: right;
    font-style: normal;
    color: var(--fg-faint);
  }
  .xl span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .xmore {
    padding-left: 32px;
    font-size: 9.5px;
    color: var(--fg-faint);
  }
  .kicker {
    flex: 1;
    font-size: 9px;
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--fg-faint);
  }
  .fn {
    font-family: var(--mono);
    font-size: 12.5px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .fn small {
    font-weight: 400;
    color: var(--fg-faint);
  }
  .cap {
    font-family: var(--serif);
    font-style: italic;
    font-size: 12px;
    line-height: 1.35;
    color: var(--fg-dim);
    margin-top: 3px;
  }
  .capedit {
    width: 100%;
    margin-top: 4px;
    font: italic 12px var(--serif);
    padding: 2px 5px;
    border: 1px solid var(--accent);
    border-radius: 4px;
    background: var(--code-bg);
    color: var(--fg);
    outline: none;
  }
  .where {
    font-family: var(--mono);
    font-size: 9.5px;
    color: var(--fg-faint);
    margin-top: 4px;
  }

  /* The code moved out from under the picture: say so, never drop it. */
  .broken {
    border: 1px dashed var(--priv);
    background: color-mix(in srgb, var(--priv) 5%, var(--code-bg));
  }
  .broken .fn {
    text-decoration: line-through;
    color: var(--fg-faint);
  }
  .broken .where,
  .ambiguous .where {
    color: var(--priv);
  }
  .ambiguous {
    border: 1px dashed color-mix(in srgb, var(--priv) 70%, var(--line));
  }
  .pending .fn,
  .outside .fn {
    color: var(--fg-dim);
  }

  /* A mark: border, a wash, and a rule down the left — the rule is what still
     reads when the node is small. */
  .toned {
    border-color: color-mix(in srgb, var(--tone) 65%, var(--line));
    background: color-mix(in srgb, var(--tone) 9%, var(--code-bg));
    box-shadow: inset 3px 0 0 var(--tone);
  }
  /* The function the code pane has selected is on the canvas: say so, quietly. */
  .current:not(.sel) {
    border-color: color-mix(in srgb, var(--accent) 60%, var(--line));
  }
  .sel {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .toned.sel {
    box-shadow:
      inset 3px 0 0 var(--tone),
      0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent);
  }

  .tools {
    position: absolute;
    left: 0;
    bottom: calc(100% + 7px);
    display: flex;
    gap: 4px;
    cursor: default;
  }
  .tools > button {
    font: 10.5px var(--sans);
    background: var(--bg-raised);
    border: 1px solid var(--line);
    border-radius: 5px;
    padding: 1px 7px;
    color: var(--fg-dim);
    white-space: nowrap;
    cursor: pointer;
  }
  .tools > button:hover {
    color: var(--fg);
  }
  .sws {
    display: flex;
    align-items: center;
    gap: 3px;
    padding: 0 5px;
    background: var(--bg-raised);
    border: 1px solid var(--line);
    border-radius: 5px;
  }
  .sw {
    width: 13px;
    height: 13px;
    padding: 0;
    border-radius: 50%;
    border: 1.5px solid var(--code-bg);
    background: var(--tone);
    box-shadow: 0 0 0 1px var(--line);
    cursor: pointer;
  }
  .sw.none {
    position: relative;
    background: var(--code-bg);
  }
  .sw.none::after {
    content: "";
    position: absolute;
    left: 50%;
    top: 1px;
    bottom: 1px;
    width: 1.5px;
    background: var(--fg-faint);
    transform: translateX(-50%) rotate(45deg);
  }
  .sw.on {
    box-shadow: 0 0 0 1.5px var(--fg);
  }

  /* Handles: a node's foot is where a line leaves, its head where one arrives.
     Only the foot is grabbable — lines are drawn top to bottom. */
  .node :global(.h) {
    width: 10px;
    height: 10px;
    background: var(--code-bg);
    border: 1.5px solid var(--fg-faint);
  }
  .node :global(.h.in) {
    cursor: default;
  }
  /* Connecting by clicks: where the line comes from, and what it can land on. */
  .linksrc {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .linkable {
    cursor: crosshair;
  }
  .linkable:hover {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 12%, transparent);
  }
  .node :global(.h.out) {
    cursor: crosshair;
  }
  .node :global(.h.out:hover) {
    background: var(--accent);
    border-color: var(--accent);
  }
  @media (prefers-reduced-motion: reduce) {
    .node {
      transition: none;
    }
  }
</style>
