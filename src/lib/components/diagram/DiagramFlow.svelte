<script lang="ts">
  // A diagram gloom's canvas. `mockup/diagrams.html` is the contract.
  //
  // Svelte Flow does the canvas — dragging, connecting, zoom, selection, the
  // note's resize handle — and this decides what it means. Nodes are references,
  // resolved live by the note's own resolver; notes are words beside the
  // picture; lines are drawn top to bottom and carry plain labels. Clicking a
  // node selects its code exactly as a chip in prose does. Nothing here is
  // walked: a diagram is explored.
  //
  // Must sit inside a SvelteFlowProvider (see DiagramCanvas): `useSvelteFlow`
  // is what turns a double-click on the pane into a place on the canvas.
  import { untrack } from "svelte";
  import {
    SvelteFlow,
    Controls,
    Background,
    BackgroundVariant,
    MarkerType,
    Panel,
    useSvelteFlow,
    type Node,
    type Edge,
    type Connection,
  } from "@xyflow/svelte";
  import "@xyflow/svelte/dist/style.css";
  import RefNode from "./RefNode.svelte";
  import NoteNode from "./NoteNode.svelte";
  import GloomEdge from "./GloomEdge.svelte";
  import Picker from "./Picker.svelte";
  import { focus } from "$lib/stores/focus.svelte";
  import { keyhint } from "$lib/stores/keyhint.svelte";
  import { refResolver } from "$lib/refs";
  import { matchModules } from "$lib/fileset";
  import { provideDiagram } from "$lib/diagramContext";
  import {
    freshId,
    parseDiagram,
    serializeDiagram,
    type Diagram,
    type PickEntry,
    type Tone,
  } from "$lib/diagram";
  import type { IndexedModule, ReadingFile } from "$lib/ipc";

  let {
    diagram,
    files,
    known,
    labels,
    index,
    current,
    onchange,
    onshowfile,
    onneed,
    onswap,
    inline = false,
  }: {
    /** The stored canvas, read once when the gloom opens. */
    diagram: string | null;
    files: ReadingFile[];
    known: string[];
    labels: Map<string, string>;
    index: IndexedModule[];
    /** The file on screen in the code pane. */
    current: string | null;
    /** The canvas changed — the shell saves it. */
    onchange: (json: string) => void;
    onshowfile?: (path: string) => Promise<void> | void;
    /** Read this file, so the picker can offer its functions. */
    onneed?: (path: string) => void;
    /** "Rather write it?" — offered only while the canvas is empty. */
    onswap?: () => void;
    /**
     * A diagram inside a note, among prose and queries. The NOTE scrolls: the
     * wheel pans the canvas only once you have clicked into it, or a page with a
     * diagram on it would catch every scroll that passed over it. Its undo keys
     * are its own only while it is the one you are working in — two diagrams on
     * a page must not both undo.
     */
    inline?: boolean;
  } = $props();

  // Clicked into, for an inline canvas. Plain DOM events set it; nothing reads
  // and writes it in one effect.
  let active = $state(false);
  function onWindowDown(e: PointerEvent) {
    if (inline) active = !!wrap?.contains(e.target as HTMLElement);
  }

  const flow = useSvelteFlow();

  // ---- the canvas as Svelte Flow sees it -----------------------------------

  const MARKER = { type: MarkerType.ArrowClosed, width: 14, height: 14, color: "var(--fg-faint)" };

  function toNode(n: Diagram["nodes"][number]): Node {
    return {
      id: n.id,
      type: n.kind,
      position: { x: n.x, y: n.y },
      data: n.kind === "ref" ? { ref: n.ref, text: n.text, tone: n.tone } : { text: n.text },
      ...(n.kind === "note" && n.w && n.h ? { width: n.w, height: n.h } : {}),
    };
  }
  function toEdge(e: Diagram["edges"][number]): Edge {
    return { id: e.id, source: e.source, target: e.target, type: "gloom", label: e.label, markerEnd: MARKER };
  }
  function current_(): Diagram {
    return {
      nodes: nodes.map((n) => {
        const d = n.data as { ref?: string; text?: string; tone?: Tone };
        const note = n.type === "note";
        return {
          id: n.id,
          kind: note ? "note" : "ref",
          ref: note ? undefined : d.ref,
          text: d.text,
          tone: note ? undefined : d.tone,
          x: n.position.x,
          y: n.position.y,
          w: note ? n.width : undefined,
          h: note ? n.height : undefined,
        };
      }),
      edges: edges.map((e) => ({
        id: e.id,
        source: e.source,
        target: e.target,
        label: typeof e.label === "string" && e.label ? e.label : undefined,
      })),
    };
  }

  const initial = parseDiagram(untrack(() => diagram));
  let nodes = $state.raw<Node[]>(initial.nodes.map(toNode));
  let edges = $state.raw<Edge[]>(initial.edges.map(toEdge));

  const nodeTypes = { ref: RefNode, note: NoteNode };
  const edgeTypes = { gloom: GloomEdge };

  // ---- saving, and undo ----------------------------------------------------
  //
  // Every change is reported (the shell debounces the save), but undo keeps a
  // snapshot only when a gesture ENDS — a drag is one step, not sixty frames of
  // one, and an edit is the text you committed, not each key. Bookkeeping that
  // only this component consults is plain `let`, never `$state`: an effect that
  // read and wrote the same state would loop (see effect-audit.py).

  let committed = serializeDiagram(initial);
  let emitted = committed;
  let gesture = 0;
  const undoStack: string[] = [];
  const redoStack: string[] = [];

  function commit(json: string) {
    if (json === committed) return;
    undoStack.push(committed);
    if (undoStack.length > 100) undoStack.shift();
    redoStack.length = 0;
    committed = json;
  }

  $effect(() => {
    const json = serializeDiagram(current_());
    if (json !== emitted) {
      emitted = json;
      onchange(json);
    }
    if (!gesture) commit(json);
  });

  function restore(json: string) {
    const d = parseDiagram(json);
    committed = json;
    nodes = d.nodes.map(toNode);
    edges = d.edges.map(toEdge);
  }
  /** Returns whether there was anything to undo — the key hint says which. */
  function undo(): boolean {
    const prev = undoStack.pop();
    if (prev === undefined) return false;
    redoStack.push(committed);
    restore(prev);
    return true;
  }
  function redo(): boolean {
    const next = redoStack.pop();
    if (next === undefined) return false;
    undoStack.push(committed);
    restore(next);
    return true;
  }
  const said = (keys: string[], did: boolean, yes: string, no: string) =>
    keyhint.show(keys, did ? yes : no, !did);

  function onKey(e: KeyboardEvent) {
    if (inline && !active) return;
    if (e.key === "Escape" && linking) {
      stopLink();
      return;
    }
    if (!(e.metaKey || e.ctrlKey)) return;
    const t = e.target as HTMLElement | null;
    if (t?.closest("input, textarea, [contenteditable]")) return;
    const k = e.key.toLowerCase();
    if (k === "z") {
      e.preventDefault();
      if (e.shiftKey) said(["⌘", "⇧", "Z"], redo(), "Redo", "Nothing to redo");
      else said(["⌘", "Z"], undo(), "Undo", "Nothing to undo");
    } else if (k === "y") {
      e.preventDefault();
      said(["⌘", "Y"], redo(), "Redo", "Nothing to redo");
    }
  }

  // ---- what a node says about the code -------------------------------------

  const resolver = $derived(refResolver(files, known, labels));
  let hovered = $state<string | null>(null);

  // ---- connecting by clicks --------------------------------------------------
  //
  // Dragging from ● to a node is Svelte Flow's gesture and stays. Beside it:
  // click ● (or Connect in a node's toolbar), then click the node the line leads
  // to. Not "every click after a selected node connects": a diagram is explored
  // by clicking its nodes, and that would turn reading it into rewiring it.

  /** The node a click-connection starts from. */
  let linking = $state<string | null>(null);
  /** Where the pointer is, in the canvas box — the loose end of the line. */
  let pointer = $state<{ x: number; y: number } | null>(null);

  function startLink(id: string) {
    linking = id;
    picking = null;
  }
  function stopLink() {
    linking = null;
    pointer = null;
  }

  /** A line from a's foot to b's head, if it is one the canvas allows. */
  function connect(source: string, target: string) {
    if (!validConnection({ source, target } as Connection)) return;
    edges = [...edges, { id: freshId(current_(), "e"), source, target, type: "gloom", markerEnd: MARKER }];
  }

  /** The source node's foot, in the canvas box — where the loose line starts. */
  const linkFrom = $derived.by(() => {
    if (!linking || !wrap) return null;
    const n = nodes.find((x) => x.id === linking);
    if (!n) return null;
    const w = n.measured?.width ?? 200;
    const ht = n.measured?.height ?? 60;
    const p = flow.flowToScreenPosition({ x: n.position.x + w / 2, y: n.position.y + ht });
    const r = wrap.getBoundingClientRect();
    return { x: p.x - r.left, y: p.y - r.top };
  });

  function view(ref: string) {
    const resolution = resolver.resolve(ref);
    const mod = /^([A-Z][A-Za-z0-9_]*(?:\.[A-Z][A-Za-z0-9_]*)*)/.exec(ref)?.[1] ?? "";
    // Null means "not read yet" while the module is in the project, and "not
    // ours" when it is not — drawn differently, because "not read yet" is not "gone".
    return { resolution, pending: resolution === null && matchModules(known, mod).length > 0 };
  }

  function resolved(ref: string) {
    const r = resolver.resolve(ref);
    return r && typeof r === "object" && !("ambiguous" in r) ? r : null;
  }

  function patchNode(id: string, data: Record<string, unknown>) {
    nodes = nodes.map((n) => (n.id === id ? { ...n, data: { ...n.data, ...data } } : n));
  }

  provideDiagram({
    view,
    excerpt(path, start, end, max = 3) {
      const src = files.find((f) => f.path === path)?.source;
      if (!src) return { lines: [], more: 0 };
      const all = src.split("\n").slice(start - 1, end);
      return {
        lines: all.slice(0, max).map((text, i) => ({ n: start + i, text })),
        more: Math.max(0, all.length - max),
      };
    },
    get hovered() {
      return hovered;
    },
    get linking() {
      return linking;
    },
    startLink,
    isCurrent(ref) {
      const r = resolved(ref);
      return !!r && !r.module && r.path === current && focus.sig === r.sig;
    },
    setTone: (id, tone) => patchNode(id, { tone }),
    setText: (id, text) => patchNode(id, { text: text || undefined }),
    setLabel(edgeId, label) {
      edges = edges.map((e) => (e.id === edgeId ? { ...e, label: label || undefined } : e));
    },
    remove(id) {
      if (hovered === id) {
        hovered = null;
        focus.peek = [];
      }
      void flow.deleteElements({ nodes: [{ id }] });
    },
    editing(on) {
      gesture = Math.max(0, gesture + (on ? 1 : -1));
      // The edit's own change lands right after it ends; commit once it has.
      if (!on) queueMicrotask(() => commit(serializeDiagram(current_())));
    },
  });

  // ---- clicking a node is clicking a chip ----------------------------------

  /**
   * Select the node's code, exactly as a reference chip does: the file comes to
   * the front, and the spans the resolver computed are the selection. A module
   * opens and selects nothing. Crossing a file is a move, never a toggle.
   */
  async function openRef(ref: string, toggle = true) {
    const r = resolved(ref);
    if (!r) return;
    const crossed = r.path !== current;
    if (crossed) await onshowfile?.(r.path);
    focus.path = r.path;
    const spans = r.module ? [] : r.ranges;
    // A node just added from the code points at what is already selected;
    // `set` would toggle that selection off. Arriving is never a toggle.
    if (crossed || !toggle) focus.select(r.sig, spans);
    else focus.set(r.sig, spans);
  }

  /** Hover tints the lines — selects, dims and scrolls nothing — when they are on screen. */
  function peek(ref: string | undefined) {
    const r = ref ? resolved(ref) : null;
    focus.peek = r && !r.module && r.path === current ? r.ranges : [];
  }

  // ---- adding things -------------------------------------------------------

  let wrap = $state<HTMLDivElement | null>(null);
  let picking = $state<{ x: number; y: number; at: { x: number; y: number }; from: string | null } | null>(null);

  const NODE_W = 200;

  /** Where the middle of the visible canvas is, in canvas units. */
  function middle() {
    const r = wrap?.getBoundingClientRect();
    if (!r) return { x: 0, y: 0 };
    const p = flow.screenToFlowPosition({ x: r.left + r.width / 2, y: r.top + r.height / 2 });
    return { x: p.x - NODE_W / 2, y: p.y - 30 };
  }

  /** Below the selected reference node, so a new node lands somewhere useful. */
  function below(): { x: number; y: number } | null {
    const sel = nodes.find((n) => n.selected && n.type === "ref");
    if (!sel) return null;
    return { x: sel.position.x, y: sel.position.y + (sel.measured?.height ?? 70) + 80 };
  }

  function openPicker(clientX: number, clientY: number, from: string | null) {
    const r = wrap?.getBoundingClientRect();
    if (!r) return;
    const p = flow.screenToFlowPosition({ x: clientX, y: clientY });
    picking = {
      x: Math.max(8, Math.min(clientX - r.left, r.width - 330)),
      y: Math.max(8, Math.min(clientY - r.top, r.height - 300)),
      at: { x: p.x - NODE_W / 2, y: p.y - 10 },
      from,
    };
  }

  function add(kind: "ref" | "note", value: string, at: { x: number; y: number }, from: string | null = null) {
    const d = current_();
    const id = freshId(d, "n");
    const node: Node = {
      id,
      type: kind,
      position: { x: Math.round(at.x), y: Math.round(at.y) },
      data: kind === "ref" ? { ref: value } : { text: value },
      selected: true,
    };
    nodes = [...nodes.map((n) => (n.selected ? { ...n, selected: false } : n)), node];
    // Connected only when you drew the line that asked for it — a node you add
    // otherwise arrives on its own.
    if (from) {
      const eid = freshId({ ...d, nodes: [...d.nodes, { id, kind, x: 0, y: 0 }] }, "e");
      edges = [...edges, { id: eid, source: from, target: id, type: "gloom", markerEnd: MARKER }];
    }
    if (kind === "ref") void openRef(value, false);
  }

  function pick(e: PickEntry) {
    if (!picking) return;
    const { at, from } = picking;
    picking = null;
    add(e.kind === "note" ? "note" : "ref", e.value, at, from);
  }

  const entries = $derived.by(() => {
    const loaded = new Map(files.map((f) => [f.path, f]));
    const out: PickEntry[] = [];
    for (const m of index) {
      out.push({ kind: "mod", value: m.module, path: m.path });
      const info = loaded.get(m.path)?.outline?.modules?.find((x) => x.name === m.module);
      if (!info) continue;
      const seen = new Set<string>();
      for (const f of info.functions) {
        if (seen.has(f.name)) continue;
        seen.add(f.name);
        out.push({ kind: "fn", value: `${m.module}.${f.name}`, priv: f.visibility === "private" });
      }
    }
    return out;
  });

  let needing: ReturnType<typeof setTimeout> | null = null;
  function onActive(e: PickEntry) {
    if (!e.path || files.some((f) => f.path === e.path)) return;
    const path = e.path;
    if (needing) clearTimeout(needing);
    needing = setTimeout(() => onneed?.(path), 150);
  }

  /**
   * Put a reference on the canvas from outside it — the code pane's *Create new
   * node*. Below the selected node if there is one, else mid-canvas; selected,
   * and its code shown without toggling the selection you just made away.
   */
  export function addRef(ref: string) {
    add("ref", ref, below() ?? middle());
  }

  function fromLabel(id: string | null): string | null {
    if (!id) return null;
    const n = nodes.find((x) => x.id === id);
    const ref = (n?.data as { ref?: string })?.ref;
    if (!ref) return null;
    const r = resolved(ref);
    return r ? r.label : ref;
  }

  // ---- the pane ------------------------------------------------------------

  function onDblClick(e: MouseEvent) {
    const t = e.target as HTMLElement;
    if (!t.closest(".svelte-flow__pane")) return;
    if (t.closest(".svelte-flow__node, .svelte-flow__edge, .svelte-flow__panel")) return;
    openPicker(e.clientX, e.clientY, null);
  }

  /** Where a drag from ● began, to tell a click on ● from a drag. */
  let dragFrom: { x: number; y: number } | null = null;

  function onConnectStart(event: MouseEvent | TouchEvent) {
    const pt = "touches" in event ? event.touches[0] : event;
    dragFrom = pt ? { x: pt.clientX, y: pt.clientY } : null;
  }

  function onConnectEnd(event: MouseEvent | TouchEvent, state: { isValid: boolean | null; fromNode: { id: string } | null; toNode: unknown }) {
    if (state.isValid || !state.fromNode) return;
    const pt = "changedTouches" in event ? event.changedTouches[0] : event;
    const from = state.fromNode.id;

    // A click on ●, not a drag: start connecting by clicks.
    if (dragFrom && Math.hypot(pt.clientX - dragFrom.x, pt.clientY - dragFrom.y) < 6) {
      startLink(from);
      return;
    }

    // Dropped on a node but not on its dot: that is still "connect to this".
    // Svelte Flow only accepts a handle (within `connectionRadius`), and a whole
    // node is the target anyone actually aims at.
    const over = document
      .elementFromPoint(pt.clientX, pt.clientY)
      ?.closest<HTMLElement>(".svelte-flow__node")
      ?.getAttribute("data-id");
    if (over) {
      connect(from, over);
      return;
    }

    // Dropped on nothing: add the next node right there, joined to the line you drew.
    if (!state.toNode) openPicker(pt.clientX, pt.clientY, from);
  }

  function validConnection(c: Connection | Edge) {
    if (c.source === c.target) return false;
    const target = nodes.find((n) => n.id === c.target);
    if (target?.type !== "ref") return false;
    return !edges.some((e) => e.source === c.source && e.target === c.target);
  }
</script>

<svelte:window onkeydown={onKey} onpointerdown={onWindowDown} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="canvas"
  class:linking={!!linking}
  class:inline
  class:active
  bind:this={wrap}
  ondblclick={onDblClick}
  onpointermove={(e) => {
    if (!linking || !wrap) return;
    const r = wrap.getBoundingClientRect();
    pointer = { x: e.clientX - r.left, y: e.clientY - r.top };
  }}
>
  <SvelteFlow
    bind:nodes
    bind:edges
    {nodeTypes}
    {edgeTypes}
    fitView
    fitViewOptions={{ padding: 0.25, maxZoom: 1.1 }}
    minZoom={0.3}
    maxZoom={2}
    zoomOnDoubleClick={false}
    zoomOnScroll={false}
    zoomOnPinch={!inline || active}
    panOnScroll={!inline || active}
    preventScrolling={!inline || active}
    deleteKey={["Backspace", "Delete"]}
    defaultEdgeOptions={{ type: "gloom", markerEnd: MARKER }}
    isValidConnection={validConnection}
    onbeforeconnect={(c) => ({ ...c, id: freshId(current_(), "e"), type: "gloom", markerEnd: MARKER })}
    onconnectstart={onConnectStart}
    onconnectend={onConnectEnd}
    clickConnect={false}
    connectionDragThreshold={3}
    onnodeclick={({ node, event }) => {
      picking = null;
      // A click on ●. Svelte Flow may report it as a connection that never
      // passed its drag threshold, or only as this click — so both start the
      // same thing, and this check comes first, or a click reported both ways
      // would start a connection and then cancel it on its own node.
      if ((event.target as Element | null)?.closest?.(".h.out")) {
        startLink(node.id);
        return;
      }
      if (linking) {
        // The second click of a click-connection: the line goes here. A note
        // is not a step, so clicking one leaves the line waiting.
        if (node.id === linking) stopLink();
        else if (node.type === "ref") {
          connect(linking, node.id);
          stopLink();
        }
        return;
      }
      if (node.type === "ref") void openRef((node.data as { ref: string }).ref);
    }}
    onnodepointerenter={({ node }) => {
      hovered = node.id;
      peek((node.data as { ref?: string }).ref);
    }}
    onnodepointerleave={() => {
      hovered = null;
      focus.peek = [];
    }}
    onnodedragstart={() => (gesture += 1)}
    onnodedragstop={() => {
      gesture = Math.max(0, gesture - 1);
      commit(serializeDiagram(current_()));
    }}
    onpaneclick={() => {
      picking = null;
      if (linking) {
        stopLink();
        return;
      }
      focus.clearFunction();
    }}
    proOptions={{ hideAttribution: true }}
  >
    <Background variant={BackgroundVariant.Dots} gap={18} size={1.2} />
    <Controls showLock={false} position="bottom-right" />
    <Panel position="top-left">
      <div class="tools">
        <button onclick={() => {
          const r = wrap?.getBoundingClientRect();
          if (r) openPicker(r.left + r.width / 2 - 160, r.top + 70, null);
        }}>+ Node</button>
        <button onclick={() => add("note", "", middle())}>+ Note</button>
      </div>
    </Panel>
    <Panel position="bottom-left">
      <span class="foot">double-click to add · select code, then Create new node · drag ● down to connect · ⌘Z undo</span>
    </Panel>
  </SvelteFlow>

  {#if linking && linkFrom}
    <!-- The loose end of a click-connection, following the pointer. -->
    <svg class="rubber" aria-hidden="true">
      {#if pointer}
        <path
          d="M{linkFrom.x},{linkFrom.y} C{linkFrom.x},{linkFrom.y + 60} {pointer.x},{pointer.y - 60} {pointer.x},{pointer.y}"
        />
      {/if}
    </svg>
    <div class="linkbar">
      Click the node this leads to · <kbd>esc</kbd> cancels
    </div>
  {/if}

  {#if !nodes.length}
    <div class="empty">
      <div>
        An empty diagram.<br />
        <b>Double-click anywhere</b> to place a reference — or select a function in the code and
        <b>+ Add</b> it.
        {#if onswap}
          <br /><button class="swap" onclick={onswap}>Rather write it? Make this a text gloom</button>
        {/if}
      </div>
    </div>
  {/if}

  {#if picking}
    <Picker
      x={picking.x}
      y={picking.y}
      {entries}
      from={fromLabel(picking.from)}
      onpick={pick}
      onactive={onActive}
      onclose={() => (picking = null)}
    />
  {/if}
</div>

<style>
  .canvas {
    position: relative;
    flex: 1;
    min-height: 0;
    /* Svelte Flow's own tokens, set from the app's, so the canvas is part of
       the pane rather than a widget dropped into it. */
    --xy-background-color: var(--code-bg);
    --xy-background-pattern-color: color-mix(in srgb, var(--fg-faint) 50%, transparent);
    --xy-edge-stroke: var(--fg-faint);
    --xy-connectionline-stroke: var(--accent);
    --xy-controls-button-background-color: var(--bg-raised);
    --xy-controls-button-background-color-hover: var(--doc-raised);
    --xy-controls-button-color: var(--fg-dim);
    --xy-controls-button-border-color: var(--line);
    --xy-controls-box-shadow: none;
    --xy-handle-background-color: var(--code-bg);
    --xy-handle-border-color: var(--fg-faint);
    --xy-selection-background-color: color-mix(in srgb, var(--accent) 8%, transparent);
    --xy-selection-border: 1px dashed var(--accent);
  }
  /* The wrapper Svelte Flow puts around every node draws nothing of its own:
     the node components draw themselves. */
  .canvas :global(.svelte-flow__node) {
    padding: 0;
    border: 0;
    background: transparent;
    box-shadow: none;
  }
  .canvas :global(.svelte-flow__controls) {
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
  }
  .canvas :global(.svelte-flow__connectionline) {
    stroke-dasharray: 4 3;
  }
  .tools {
    display: flex;
    gap: 6px;
  }
  .rubber {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 4;
  }
  .rubber path {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.6;
    stroke-dasharray: 4 3;
  }
  .linkbar {
    position: absolute;
    top: 10px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 5;
    font: 11px var(--sans);
    color: var(--fg-dim);
    background: var(--bg-raised);
    border: 1px solid color-mix(in srgb, var(--accent) 45%, var(--line));
    border-radius: 999px;
    padding: 3px 12px;
    pointer-events: none;
  }
  .linkbar kbd {
    font: 10px var(--mono);
    border: 1px solid var(--line);
    border-radius: 3px;
    padding: 0 4px;
  }
  .linking :global(.svelte-flow__pane) {
    cursor: crosshair;
  }
  .tools button {
    font: 11px var(--sans);
    background: var(--bg-raised);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 3px 9px;
    color: var(--fg-dim);
    cursor: pointer;
  }
  .tools button:hover {
    color: var(--fg);
    border-color: var(--fg-faint);
  }
  .foot {
    font-size: 10.5px;
    color: var(--fg-faint);
  }
  .empty {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
  }
  .empty div {
    max-width: 360px;
    text-align: center;
    font-family: var(--serif);
    font-size: 15px;
    line-height: 1.55;
    color: var(--fg-faint);
  }
  .empty b {
    font-family: var(--sans);
    font-size: 12px;
    color: var(--fg-dim);
  }
  .swap {
    pointer-events: auto;
    margin-top: 14px;
    font: 12px var(--sans);
    color: var(--gloom-deep);
    background: transparent;
    border: 1px dashed color-mix(in srgb, var(--gloom-deep) 45%, transparent);
    border-radius: 6px;
    padding: 4px 11px;
    cursor: pointer;
  }
  .swap:hover {
    background: color-mix(in srgb, var(--gloom-deep) 8%, transparent);
    border-style: solid;
  }
</style>
