// A diagram gloom's canvas: what is stored, and what it says about the code.
//
// `mockup/diagrams.html` is the contract. A diagram is a second kind of gloom,
// beside the text one: references you place and connect, explored by clicking
// rather than walked. It holds what a note holds — references and your own
// words — plus where you put them. Never the code: a node is a reference, and
// it is resolved against the live source on every render exactly as a chip in
// prose is, by the same resolver, so it follows a function that moved and
// strikes itself through when the function is gone.
//
//   node  a reference — `MyApp.Billing`, `MyApp.Billing.charge`, `…/2`, `…/2:3-6`
//         — or a note: free text placed beside the picture, with no handles. A
//         note explains; it is not a step, so nothing connects to it.
//   edge  yours to draw, top to bottom, with an optional label in plain words.
//         NOT a reference: only nodes point at code.
//
// Pure, so it is probed headlessly rather than clicked at.

export type Tone = "read" | "pub" | "mark" | "at";

/** The marks a node can carry — tokens the app already has. Not the accent (that
 *  means selected) and not amber (that means something is gone). */
export const TONES: Tone[] = ["read", "pub", "mark", "at"];

export interface DiagramNode {
  id: string;
  kind: "ref" | "note";
  /** The full reference, for `kind: "ref"`. */
  ref?: string;
  /** A note's words, or a reference node's caption. */
  text?: string;
  x: number;
  y: number;
  /** A note's size, once you have dragged its corner; unsized notes wrap at a cap. */
  w?: number;
  h?: number;
  tone?: Tone;
}

export interface DiagramEdge {
  id: string;
  source: string;
  target: string;
  /** Plain words on the line — what happens along it. */
  label?: string;
}

export interface Diagram {
  nodes: DiagramNode[];
  edges: DiagramEdge[];
}

export const emptyDiagram = (): Diagram => ({ nodes: [], edges: [] });

const num = (v: unknown, d = 0) => (typeof v === "number" && Number.isFinite(v) ? v : d);
const str = (v: unknown) => (typeof v === "string" && v ? v : undefined);

/**
 * Read a stored canvas. Forgiving about shape — a field this version does not
 * know is dropped, a node missing its reference is dropped, and an edge whose
 * end is gone is dropped — because a diagram that will not open is worse than
 * one that opens with a dangling line missing. Unreadable JSON is an empty
 * canvas, never a thrown error in the middle of opening a gloom.
 */
export function parseDiagram(json: string | null | undefined): Diagram {
  if (!json) return emptyDiagram();
  let raw: unknown;
  try {
    raw = JSON.parse(json);
  } catch {
    return emptyDiagram();
  }
  const r = (raw ?? {}) as { nodes?: unknown; edges?: unknown };
  const nodes: DiagramNode[] = [];
  for (const n of Array.isArray(r.nodes) ? r.nodes : []) {
    const o = (n ?? {}) as Record<string, unknown>;
    const id = str(o.id);
    const kind = o.kind === "note" ? "note" : o.kind === "ref" ? "ref" : null;
    if (!id || !kind) continue;
    if (kind === "ref" && !str(o.ref)) continue;
    const node: DiagramNode = { id, kind, x: num(o.x), y: num(o.y) };
    if (kind === "ref") node.ref = str(o.ref);
    if (str(o.text)) node.text = str(o.text);
    if (kind === "note" && num(o.w) > 0 && num(o.h) > 0) {
      node.w = num(o.w);
      node.h = num(o.h);
    }
    if (TONES.includes(o.tone as Tone)) node.tone = o.tone as Tone;
    nodes.push(node);
  }
  const refIds = new Set(nodes.filter((n) => n.kind === "ref").map((n) => n.id));
  const edges: DiagramEdge[] = [];
  for (const e of Array.isArray(r.edges) ? r.edges : []) {
    const o = (e ?? {}) as Record<string, unknown>;
    const id = str(o.id), source = str(o.source), target = str(o.target);
    if (!id || !source || !target || source === target) continue;
    // A note is not a step: an edge to or from one is not kept.
    if (!refIds.has(source) || !refIds.has(target)) continue;
    const edge: DiagramEdge = { id, source, target };
    if (str(o.label)) edge.label = str(o.label);
    edges.push(edge);
  }
  return { nodes, edges };
}

/** Stable JSON: the same canvas always serializes to the same string, so
 *  "did anything change?" is a string comparison. */
export function serializeDiagram(d: Diagram): string {
  return JSON.stringify({
    nodes: d.nodes.map((n) => ({
      id: n.id,
      kind: n.kind,
      ...(n.ref ? { ref: n.ref } : {}),
      ...(n.text ? { text: n.text } : {}),
      x: Math.round(n.x),
      y: Math.round(n.y),
      ...(n.w && n.h ? { w: Math.round(n.w), h: Math.round(n.h) } : {}),
      ...(n.tone ? { tone: n.tone } : {}),
    })),
    edges: d.edges.map((e) => ({
      id: e.id,
      source: e.source,
      target: e.target,
      ...(e.label ? { label: e.label } : {}),
    })),
  });
}

/** Reading order on a canvas: top to bottom, then left to right. */
export function readingOrder<T extends { x: number; y: number }>(nodes: T[]): T[] {
  return [...nodes].sort((a, b) => a.y - b.y || a.x - b.x);
}

const escapeMd = (s: string) => s.replace(/`/g, "'");

/**
 * The diagram written out as prose: each reference as inline code, each note
 * as a paragraph, in reading order.
 *
 * Not a format anything stores — a way of asking the questions the text gloom
 * already has answers for, with the SAME machinery. Which files does it name
 * (`namedPaths`)? Which references are struck through, and what does it walk
 * (`factsOf`, which renders with the note's own resolver)? What does it say
 * (the Hub's filter)? A second resolver for diagrams would be a second opinion,
 * and the day the two disagreed a node would be fine on the canvas and broken
 * in the Hub.
 *
 * A note becomes the lead, the way a text gloom's first paragraph does; a
 * caption is said after its reference.
 */
export function diagramProse(d: Diagram): string {
  const parts: string[] = [];
  for (const n of readingOrder(d.nodes)) {
    if (n.kind === "ref" && n.ref) {
      parts.push(`- \`${n.ref}\`${n.text ? ` — ${escapeMd(n.text)}` : ""}`);
    } else if (n.kind === "note" && n.text) {
      parts.push(`\n${escapeMd(n.text)}\n`);
    }
  }
  for (const e of d.edges) if (e.label) parts.push(`\n${escapeMd(e.label)}\n`);
  return parts.join("\n");
}

/** The text a gloom of either kind is about — what the Hub, the file loader and
 *  search read. */
export function proseOf(g: { kind?: string; markdown: string; diagram?: string | null }): string {
  return g.kind === "diagram" ? diagramProse(parseDiagram(g.diagram)) : withDiagramsAsProse(g.markdown);
}

/**
 * A note's ```diagram fences, written out as their references and notes — so
 * the Hub's health, the file loader and the tree's dots read a diagram in a note
 * exactly as they read a diagram gloom. One opinion about health, still.
 */
export function withDiagramsAsProse(markdown: string): string {
  return markdown.replace(/^(`{3,})diagram[^\n]*\n([\s\S]*?)\n\1[ \t]*$/gm, (_, _f, json) => diagramProse(parseDiagram(json)));
}

/** A ```diagram fence around a canvas — longer fences if a note's text needs them. */
export function diagramFence(json: string): string[] {
  let fence = "```";
  while (json.includes(fence)) fence += "`";
  return [fence + "diagram", json, fence];
}

/** What the add-a-node picker offers. */
export interface PickEntry {
  kind: "mod" | "fn" | "note";
  /** The reference stored, or a note's text. */
  value: string;
  /** For a module entry, its file — read when it is highlighted, so its
   *  functions can be offered under it. */
  path?: string;
  priv?: boolean;
  /** Typed in full rather than picked from the list — used as written. */
  typed?: boolean;
}

interface FnSpan {
  name: string;
  arity: number;
  line: number;
  endLine: number;
  clauseRanges?: { start: number; end: number }[] | null;
}

/**
 * File lines `start`–`end` as a reference, or why they cannot be one.
 *
 * Lines are written inside a function, counted from its first `def` line —
 * `IC.Pipeline.handle_message/3:5-8` — the same form a reference in prose uses,
 * because it is the form that follows the code: an edit anywhere else in the
 * file cannot move it, and when the function shrinks under it the node strikes
 * through rather than quietly pointing at whatever came next. So the range has
 * to sit inside one function (any clause of it); lines outside every function —
 * a `use`, an attribute, the gap between two defs — cannot be a reference, and
 * the answer says so rather than inventing an anchor that would drift.
 *
 * The narrowest function containing the range wins, and its arity is written
 * out: a line belongs to one arity, and counting from the first line of
 * *every* arity would shift the moment another arity was added above it.
 */
export function linesRef(
  module: { name: string; functions: FnSpan[] },
  start: number,
  end: number,
): { ref: string; label: string } | { outside: true } {
  const lo = Math.min(start, end);
  const hi = Math.max(start, end);
  let best: { f: FnSpan; first: number; last: number } | null = null;
  for (const f of module.functions) {
    const clauses = f.clauseRanges?.length ? f.clauseRanges : [{ start: f.line, end: f.endLine }];
    // Counted from the `def` line, exactly as `refResolver`'s `linesIn` reads it back.
    const first = f.line;
    const last = Math.max(f.endLine, ...clauses.map((c) => c.end));
    if (lo < first || hi > last) continue;
    if (!best || last - first < best.last - best.first) best = { f, first, last };
  }
  if (!best) return { outside: true };
  const a = lo - best.first + 1;
  const b = hi - best.first + 1;
  const lines = a === b ? `:${a}` : `:${a}-${b}`;
  const sig = `${best.f.name}/${best.f.arity}`;
  return { ref: `${module.name}.${sig}${lines}`, label: `${sig}${lines}` };
}

/** A fresh id that is not already on the canvas. */
export function freshId(d: Diagram, prefix = "n"): string {
  const taken = new Set([...d.nodes.map((n) => n.id), ...d.edges.map((e) => e.id)]);
  for (let i = d.nodes.length + d.edges.length + 1; ; i++) {
    const id = `${prefix}${i}`;
    if (!taken.has(id)) return id;
  }
}

/**
 * What is selected in the code, as a node — or why it cannot be one, or null
 * when nothing is selected. Read by the code pane's *Create new node*.
 *
 * Lines first: a range dragged in the gutter or ⇧-clicked (`focus.sig` starts
 * `line`), else the review cursor's line. They become a reference inside their
 * function. Otherwise a selected function, written as `/` writes it — every
 * arity. Any module in the file may hold the lines, so each is asked.
 */
export function selectionRef(
  modules: { name: string; functions: (FnSpan & { name: string })[] }[],
  sel: { sig: string; ranges: { start: number; end: number }[]; cursor: number | null },
): { ref: string; label: string } | { outside: string } | null {
  if (!modules.length) return null;
  const hand = sel.ranges.length && sel.sig.startsWith("line") ? sel.ranges[0] : null;
  const span = hand ?? (sel.cursor !== null ? { start: sel.cursor, end: sel.cursor } : null);
  if (span) {
    for (const m of modules) {
      const r = linesRef(m, span.start, span.end);
      if (!("outside" in r)) return r;
    }
    const n = span.start === span.end ? `Line ${span.start} is` : `Lines ${span.start}–${span.end} are`;
    return { outside: `${n} outside any function` };
  }
  if (!sel.ranges.length || !sel.sig.includes("/")) return null;
  const name = sel.sig.split("/")[0];
  const m = modules.find((x) => x.functions.some((f) => f.name === name));
  return m ? { ref: `${m.name}.${name}`, label: name } : null;
}
