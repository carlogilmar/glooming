// A Gloom-lang answer, drawn — and laid out as a list or a tree.
//
// The graph is **the Woop's reach diagram, asked a question** (`deps.ts`,
// `mockup/deps.html`): boundaries with their functions inside, and only the lines
// that pierce them. `called_by()` is every calling module reaching the one thing
// on the right; `reaches()` is exactly the Woop's picture of one function. A
// `depth:` answer unrolls into one column per hop, calls always running left to
// right. `mockup/ask.html` is the contract.
//
// Pure: strings and numbers in, markup and rows out — probed with esbuild, like
// the rest of `src/lib`.

import type { QItem, QOrigin, QSite, QStep, QCycle, Ink } from "$lib/ipc";

const esc = (s: string) =>
  s.replace(/[&<>"]/g, (c) => (c === "&" ? "&amp;" : c === "<" ? "&lt;" : c === ">" ? "&gt;" : "&quot;"));

export type Labels = Record<string, string>;
const L = (labels: Labels, name: string) => labels[name] ?? name;
const KIND_WORD: Record<Ink, string> = { app: "your app", lib: "library", std: "stdlib" };

/** A function's identity, as nodes and edges are keyed. */
export const fnId = (module: string, name: string, arity: number) => `${module}.${name}/${arity}`;

/** What a call reaches: `charge/2`, or nothing past the module when a macro only names it. */
export const targetFn = (t: { fun: string; arity: number }) => (t.fun ? `${t.fun}/${t.arity}` : "");

/** Where a call is written: its function, or the macro outside any function. */
export const callerOf = (it: { caller: { name: string; arity: number } | null; at: string | null }) =>
  it.caller ? `${it.caller.name}/${it.caller.arity}` : (it.at ?? "(module body)");

/** The identity an item stands for in a graph — what a click pins. */
export function pinOf(it: QItem): string {
  if (it.kind === "module") return it.module;
  if (it.kind === "fn" || it.kind === "step") return fnId(it.module, it.name, it.arity);
  if (it.kind === "test") return `test:${it.rel}:${it.line}`;
  if (it.kind === "cycle") return it.modules.join(">");
  return it.out
    ? fnId(it.target.module, it.target.fun, it.target.arity)
    : it.caller
      ? fnId(it.module, it.caller.name, it.caller.arity)
      : it.module;
}

/** A stable key per result, so a code change can ring what is new. */
export function keyOf(it: QItem): string {
  if (it.kind === "site") return `${it.module}:${it.line}:${it.target.module}.${it.target.fun}`;
  if (it.kind === "fn" || it.kind === "step") return fnId(it.module, it.name, it.arity);
  if (it.kind === "test") return `${it.rel}:${it.line}`;
  if (it.kind === "cycle") return it.modules.join(">");
  return it.module;
}

export const deep = (items: QItem[]) => items.some((i) => i.kind === "site" && i.hop > 1);

/**
 * Clip a label to `px` of mono text at `charW` per character, keeping its END —
 * `…AiVetted.MessageOperations` says which module; `ImpactPipeline.AiVe…` says
 * only which app. The full text goes in a `<title>`.
 */
function fit(text: string, px: number, charW: number): string {
  const max = Math.max(4, Math.floor(px / charW));
  return text.length <= max ? text : "…" + text.slice(text.length - max + 1);
}

// ---- rows -------------------------------------------------------------------

export interface Row {
  /** Index into the answer's items; null for a tree's root. */
  at: number | null;
  /** The tree's drawing — `│  └─ ` — empty for a flat list. */
  branch: string;
  /** Shown: the module's shortest unique name, then the function. */
  name: string;
  /** The full name, for the tooltip. */
  full: string;
  /** Shown: the file's name and the line — the directory is in `whereFull`. */
  where: string;
  whereFull: string;
  tag: string | null;
  key: string;
  /** A tree's root opens the function asked about. */
  root?: { module: string; fun: string };
}

/** `lib/impact_pipeline/ai_vetted/message_operations.ex` → `message_operations.ex`. */
const fileOf = (rel: string) => rel.slice(rel.lastIndexOf("/") + 1);

/**
 * A diagram drawn at its own size — one unit a pixel — so its names are the
 * size of the list's and never shrink with the pane. Fitting a fixed 760-wide
 * viewBox to the pane is what made a four-hop chain unreadable: five columns of
 * 106px boxes, every name clipped, and the whole picture scaled down on top. A
 * wide one scrolls sideways in its own box instead (`.graph`).
 */
const natural = (W: number, H: number, body: string) =>
  `<svg class="reach" viewBox="0 0 ${W} ${H}" style="width:${W}px;height:${H}px;max-width:none;max-height:none;margin:4px auto 2px">${body}</svg>`;

/** Mono text's width at the graph's sizes: 12.5px names, 11px tracked capitals. */
const NAME_W = 7.6, CAPS_W = 7.6, MARK_W = 7.2;

/**
 * One row per result: what it is, then where — both short. A module shows as
 * its shortest unique name (the chip's rule), the place as file and line; the
 * full name and the full path are the row's tooltip. In full,
 * `ImpactPipeline.AiVetted.MessageOperations.decode_message/2` beside
 * `lib/impact_pipeline/ai_vetted/message_operations.ex:12` was a wall to read.
 */
export function listRows(items: QItem[], labels: Labels = {}): Row[] {
  return items.map((it, at) => {
    if (it.kind === "site") {
      const [module, fn] = it.out ? [it.target.module, targetFn(it.target)] : [it.module, it.caller ? callerOf(it) : null];
      const outside = it.out && !it.target.inProject;
      const named = (m: string) => (it.caller || it.out ? (fn ? `${m}.${fn}` : m) : `${m} · ${callerOf(it)}`);
      return {
        at,
        branch: "",
        name: named(L(labels, module)),
        full: named(module),
        where: `${fileOf(it.rel)}:${it.line}`,
        whereFull: `${it.rel}:${it.line}`,
        tag: outside ? "outside the project" : null,
        key: keyOf(it),
      };
    }
    if (it.kind === "module") {
      const tag = it.how ?? (it.count != null ? `${it.count} call${it.count === 1 ? "" : "s"}` : null);
      return { at, branch: "", name: L(labels, it.module), full: it.module, where: fileOf(it.rel), whereFull: it.rel, tag, key: keyOf(it) };
    }
    if (it.kind !== "fn") {
      // Tests, cycles and steps are drawn by their own rows (QueryCell); this is
      // the plain fallback.
      const name = it.kind === "cycle" ? it.modules.map((m) => L(labels, m)).join(" → ") : it.kind === "test" ? it.name : `${L(labels, it.module)}.${it.name}/${it.arity}`;
      const rel = it.kind === "cycle" ? "" : it.rel;
      const line = it.kind === "cycle" ? 0 : it.line;
      return { at, branch: "", name, full: name, where: rel ? `${fileOf(rel)}:${line}` : "", whereFull: rel ? `${rel}:${line}` : "", tag: null, key: keyOf(it) };
    }
    return {
      at,
      branch: "",
      name: `${L(labels, it.module)}.${it.name}/${it.arity}`,
      full: `${it.module}.${it.name}/${it.arity}`,
      where: `${fileOf(it.rel)}:${it.line}`,
      whereFull: `${it.rel}:${it.line}`,
      tag: it.detail ?? (it.private ? "private" : null),
      key: keyOf(it),
    };
  });
}

/**
 * A module in, a module-level answer out: the call sites grouped by the module
 * on their far end — who calls, for `called_by()`; what is called, for
 * `reaches()` — each with its count, opening into its sites. Calls a module
 * makes to itself are not a dependency, and are left out.
 */
export interface ModuleGroup {
  module: string;
  label: string;
  rel: string | null;
  ink: Ink;
  sites: { site: QSite; at: number }[];
}
export function moduleGroups(items: QItem[], labels: Labels): ModuleGroup[] {
  const by = new Map<string, ModuleGroup>();
  items.forEach((it, at) => {
    if (it.kind !== "site" || it.target.module === it.module) return;
    const module = it.out ? it.target.module : it.module;
    let g = by.get(module);
    if (!g) {
      g = { module, label: L(labels, module), rel: it.out ? null : it.rel, ink: it.out ? it.target.ink : "app", sites: [] };
      by.set(module, g);
    }
    g.sites.push({ site: it, at });
  });
  // Your app first, then libraries, then the standard library; by count within.
  const rank: Record<Ink, number> = { app: 0, lib: 1, std: 2 };
  return [...by.values()].sort((a, b) => rank[a.ink] - rank[b.ink] || b.sites.length - a.sites.length || a.label.localeCompare(b.label));
}

const shortId = (labels: Labels, id: string) => {
  const mod = id.slice(0, id.lastIndexOf(".", id.indexOf("/")));
  return `${L(labels, mod)}${id.slice(mod.length)}`;
};

/**
 * `depth: N` as a tree, so the chain survives: each function under the one it
 * leads to. For `called_by()` the root is the thing asked about and its callers
 * hang below; for `reaches()` the root is the caller. A flat list with "hop 2"
 * tags lost exactly what a deep query is for — that renew_due calls renew,
 * which calls charge. A chain that comes back on itself is drawn once.
 */
export function treeRows(items: QItem[], labels: Labels): Row[] {
  const sites = items.map((it, at) => ({ it, at })).filter((x): x is { it: QSite; at: number } => x.it.kind === "site" && !!x.it.caller);
  if (!sites.length) return listRows(items, labels);
  const out = sites[0].it.out;
  const kids = new Map<string, { id: string; it: QSite; at: number }[]>();
  const roots: string[] = [];
  for (const { it, at } of sites) {
    const caller = fnId(it.module, it.caller!.name, it.caller!.arity);
    const callee = fnId(it.target.module, it.target.fun, it.target.arity);
    const [parent, child] = out ? [caller, callee] : [callee, caller];
    if (it.hop === 1 && !roots.includes(parent)) roots.push(parent);
    const l = kids.get(parent) ?? [];
    l.push({ id: child, it, at });
    kids.set(parent, l);
  }
  const rows: Row[] = [];
  const walk = (node: string, prefix: string, path: Set<string>) => {
    const list = kids.get(node) ?? [];
    list.forEach((k, i) => {
      const last = i === list.length - 1;
      const looped = path.has(k.id);
      const outside = out && !k.it.target.inProject;
      const tag = [outside && "outside the project", looped && "loops back"].filter(Boolean).join(" · ") || null;
      rows.push({
        at: k.at,
        branch: prefix + (last ? "└─ " : "├─ "),
        name: shortId(labels, k.id),
        full: k.id,
        where: `${fileOf(k.it.rel)}:${k.it.line}`,
        whereFull: `${k.it.rel}:${k.it.line}`,
        tag,
        key: keyOf(k.it),
      });
      if (!looped) walk(k.id, prefix + (last ? "   " : "│  "), new Set([...path, k.id]));
    });
  };
  for (const r of roots) {
    const mod = r.slice(0, r.lastIndexOf(".", r.indexOf("/")));
    rows.push({ at: null, branch: "", name: shortId(labels, r), full: r, where: "", whereFull: "", tag: null, key: `root:${r}`, root: { module: mod, fun: r.slice(mod.length + 1) } });
    walk(r, "", new Set([r]));
  }
  return rows;
}

// ---- the reach diagram, asked a question --------------------------------------

/**
 * One hop. The left column is boundaries — one per module, its functions inside
 * in source order — and the right column is what they reach, by module, a dot
 * per function, ordered by the barycentre of its callers so lines stay parallel.
 */
export function reachSvg(items: QItem[], origin: QOrigin, labels: Labels, fresh: Set<string>): string {
  type R = { key: string; label: string; line: number; at: number; isNew: boolean; y: number; title?: string };
  const groups = new Map<string, Map<string, R>>();
  const targets = new Map<string, Set<string>>();
  const inkOf = new Map<string, Ink>();
  const edges: { from: R; to: string; ink: Ink }[] = [];
  const row = (module: string, key: string, label: string, line: number, at: number, isNew: boolean) => {
    const g = groups.get(module) ?? new Map<string, R>();
    groups.set(module, g);
    const r = g.get(key) ?? { key, label, line, at, isNew: false, y: 0 };
    r.isNew ||= isNew;
    g.set(key, r);
    return r;
  };
  const target = (module: string, fn: string, ink: Ink) => {
    const t = targets.get(module) ?? new Set<string>();
    t.add(fn);
    targets.set(module, t);
    inkOf.set(module, ink);
  };
  // A whole module asked about is met at its name, not at a `*` row under it.
  const originFn = origin.fun ? `${origin.fun}${origin.arity != null ? `/${origin.arity}` : ""}` : "";
  items.forEach((it, at) => {
    const isNew = fresh.has(keyOf(it));
    if (it.kind === "site") {
      const fn = targetFn(it.target);
      const callerKey = it.caller ? fnId(it.module, it.caller.name, it.caller.arity) : `${it.module}:${callerOf(it)}`;
      const r = row(it.module, callerKey, callerOf(it), it.caller?.line ?? it.line, at, isNew);
      target(it.target.module, fn, it.target.ink);
      edges.push({ from: r, to: `${it.target.module}.${fn}`, ink: it.target.ink });
    } else if (it.kind === "module" && it.how) {
      // `used_by()`: the module IS the node — its name, not the word "use" — and
      // the line meets the module it is built on, not a "use" row beneath it.
      // How it is built on it (`use`, `@behaviour`) is in the tooltip.
      const r = row(it.module, it.module, L(labels, it.module), it.line, at, isNew);
      r.title = `${it.module} — ${it.how}, line ${it.line}`;
      target(origin.module, "", origin.ink);
      edges.push({ from: r, to: `${origin.module}.`, ink: origin.ink });
    } else if (it.kind === "module") {
      const label = it.count != null ? `${it.count} call${it.count === 1 ? "" : "s"}` : "—";
      const r = row(it.module, it.module, label, it.line, at, isNew);
      target(origin.module, originFn, origin.ink);
      edges.push({ from: r, to: `${origin.module}.${originFn}`, ink: origin.ink });
    }
  });

  const W = 760, BX = 34, BW = 290, OUT_X = 500, DOT_X = OUT_X - 18, PITCH = 30;
  const left = [...groups.entries()].map(([module, rows]) => ({ module, rows: [...rows.values()].sort((a, b) => a.line - b.line), y: 0, h: 0 }));
  const leftH = left.reduce((h, g) => h + 24 + g.rows.length * PITCH + 28, 0) - 14;
  let y0 = 0;
  const rowY = new Map<R, number>();
  left.forEach((g) => {
    y0 += 24;
    g.rows.forEach((r) => {
      rowY.set(r, y0 + 7 + PITCH / 2);
      y0 += PITCH;
    });
    y0 += 28;
  });
  const right = [...targets.entries()]
    .map(([module, fns]) => {
      const ys = edges.filter((e) => e.to.startsWith(module + ".")).map((e) => rowY.get(e.from) ?? 0);
      return { module, fns: [...fns].sort(), bary: ys.reduce((a, b) => a + b, 0) / Math.max(ys.length, 1), y: 0 };
    })
    .sort((a, b) => a.bary - b.bary);
  const rightH = right.reduce((h, d) => h + 22 + d.fns.filter((f) => f).length * 19 + 16, 0) - 16;
  const H = Math.max(leftH, rightH) + 24;
  const parts: string[] = [];
  let y = 12 + (H - 24 - leftH) / 2;
  for (const g of left) {
    const boxY = y + 24, boxH = g.rows.length * PITCH + 14;
    // A box whose one row is the module itself needs no label over it saying so.
    const self = g.rows.every((r) => r.key === g.module && r.title);
    parts.push(`<rect class="bound" x="${BX}" y="${boxY}" width="${BW}" height="${boxH}" rx="10"/>`);
    if (!self)
      parts.push(
        `<text class="bound-label" x="${BX + 14}" y="${boxY - 8}"><title>${esc(g.module)}</title>${esc(fit(L(labels, g.module), BW - 20, 8.4))}</text>`,
      );
    g.rows.forEach((r, i) => (r.y = boxY + 7 + i * PITCH + PITCH / 2));
    y = boxY + boxH + 14;
  }
  const dotY = new Map<string, number>();
  y = 12 + (H - 24 - rightH) / 2 + 8;
  for (const d of right) {
    d.y = y;
    y += 22;
    for (const f of d.fns) {
      // "" is the module itself: its dot sits on its name.
      if (!f) {
        dotY.set(`${d.module}.`, d.y);
        continue;
      }
      dotY.set(`${d.module}.${f}`, y);
      y += 19;
    }
    y += 16;
  }
  const x1 = BX + BW, c = (DOT_X - x1) * 0.55;
  for (const e of edges) {
    const ya = e.from.y, yb = dotY.get(e.to) ?? 0;
    parts.push(
      `<path class="edge ${e.ink}" data-from="${esc(e.from.key)}" data-to="${esc(e.to)}" d="M${x1},${ya} C${x1 + c},${ya} ${DOT_X - c},${yb} ${DOT_X},${yb}"/>`,
      `<path class="head ${e.ink}" data-from="${esc(e.from.key)}" data-to="${esc(e.to)}" d="M${DOT_X - 9},${yb - 4} L${DOT_X - 2},${yb} L${DOT_X - 9},${yb + 4} Z"/>`,
    );
  }
  for (const g of left)
    for (const r of g.rows)
      parts.push(
        `<g class="fn${r.isNew ? " new" : ""}" data-k="${r.at}" data-node="${esc(r.key)}" role="button" tabindex="0">`,
        `<rect class="fn-hit" x="${BX + 6}" y="${r.y - 13}" width="${BW - 12}" height="26" rx="5"/>`,
        `<text class="fn-name" x="${BX + 18}" y="${r.y + 4}"><title>${esc(r.title ?? r.label)}</title>${esc(fit(r.label, BW - 64, 7.6))}</text>`,
        `<text class="fn-line" x="${BX + BW - 18}" y="${r.y + 4}" text-anchor="end">${r.line}</text></g>`,
        `<circle class="pierce" cx="${x1}" cy="${r.y}" r="3.5"/>`,
      );
  for (const d of right) {
    const ink = inkOf.get(d.module) ?? "lib", shown = fit(L(labels, d.module), W - OUT_X - 70, 7.3);
    const name = [
      `<text class="mod-name ${ink}" x="${OUT_X}" y="${d.y + 4}"><title>${esc(d.module)}</title>${esc(shown)}</text>`,
      `<text class="mod-kind" x="${OUT_X + shown.length * 7.3 + 12}" y="${d.y + 4}">${KIND_WORD[ink]}</text>`,
    ];
    if (d.fns.includes(""))
      parts.push(
        `<g class="rfn" data-node="${esc(`${d.module}.`)}" data-mod="${esc(d.module)}" data-f="" role="button" tabindex="0">`,
        `<rect class="rfn-hit" x="${DOT_X - 8}" y="${d.y - 11}" width="${W - DOT_X}" height="22" rx="5"/>`,
        `<circle class="dot ${ink}" cx="${DOT_X}" cy="${d.y}" r="3"/>`,
        ...name,
        `</g>`,
      );
    else parts.push(...name);
    for (const f of d.fns.filter((x) => x)) {
      const yy = dotY.get(`${d.module}.${f}`) ?? 0;
      parts.push(
        `<g class="rfn" data-node="${esc(`${d.module}.${f}`)}" data-mod="${esc(d.module)}" data-f="${esc(f)}" role="button" tabindex="0">`,
        `<rect class="rfn-hit" x="${DOT_X - 8}" y="${yy - 11}" width="${W - DOT_X}" height="22" rx="5"/>`,
        `<circle class="dot ${ink}" cx="${DOT_X}" cy="${yy}" r="3"/>`,
        `<text class="rfn-name" x="${DOT_X + 14}" y="${yy + 4}"><title>${esc(f)}</title>${esc(fit(f, W - DOT_X - 22, 7))}</text></g>`,
      );
    }
  }
  return `<svg class="reach" viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMid meet">${parts.join("")}</svg>`;
}

/**
 * `depth: N` — the reach diagram, unrolled: one column per hop, boundaries in
 * each, calls running left to right. For `called_by()` the thing asked about is
 * the rightmost column and its callers' callers walk out to the left; for
 * `reaches()` it is the leftmost.
 */
export function chainSvg(
  items: QItem[],
  labels: Labels,
  fresh: Set<string>,
  marks?: Map<string, { word: string; verdict: string }>,
): string {
  const sites = items.filter((i): i is QSite => i.kind === "site" && !!i.caller);
  if (!sites.length) return "";
  const out = sites[0].out;
  type N = { id: string; module: string; label: string; line: number | null; col: number; isNew: boolean; ink: Ink };
  const nodes = new Map<string, N>();
  const node = (module: string, name: string, arity: number, line: number | null, col: number, ink: Ink, isNew: boolean) => {
    const id = fnId(module, name, arity);
    let n = nodes.get(id);
    if (!n) {
      n = { id, module, label: `${name}/${arity}`, line, col, isNew: false, ink };
      nodes.set(id, n);
    } else {
      if (col < n.col) n.col = col;
      n.line ??= line;
    }
    n.isNew ||= isNew;
    return n;
  };
  const edges: { from: string; to: string; ink: Ink }[] = [];
  for (const it of sites) {
    const isNew = fresh.has(keyOf(it));
    const c = it.caller!;
    const caller = node(it.module, c.name, c.arity, c.line, out ? it.hop - 1 : it.hop, "app", isNew);
    const callee = node(it.target.module, it.target.fun, it.target.arity, null, out ? it.hop : it.hop - 1, it.target.ink, isNew);
    edges.push({ from: caller.id, to: callee.id, ink: it.target.ink });
  }
  const ncols = Math.max(...[...nodes.values()].map((n) => n.col)) + 1;
  // Every column as wide as the longest name it has to hold — a function with
  // its mark or line on the right, or a module's label above its boundary.
  const need = Math.max(
    ...[...nodes.values()].map((n) => {
      const m = marks?.get(n.id);
      return n.label.length * NAME_W + 30 + (m ? m.word.length * MARK_W + 18 : n.line != null ? 40 : 0);
    }),
    ...[...nodes.values()].map((n) => L(labels, n.module).length * CAPS_W + 18),
  );
  const BW = Math.round(Math.min(360, Math.max(170, need))), ROWH = 26, LABEL = 20, GAP = 14, COLGAP = 64, PAD = 8;
  const W = PAD * 2 + ncols * BW + (ncols - 1) * COLGAP;
  const xOf = (c: number) => PAD + (out ? c : ncols - 1 - c) * (BW + COLGAP);
  type G = { module: string; rows: N[]; ink: Ink; y: number; h: number; bary: number };
  const cols: G[][] = Array.from({ length: ncols }, () => []);
  for (const n of nodes.values()) {
    let g = cols[n.col].find((g) => g.module === n.module);
    if (!g) {
      g = { module: n.module, rows: [], ink: n.ink, y: 0, h: 0, bary: 0 };
      cols[n.col].push(g);
    }
    g.rows.push(n);
  }
  const yOf = new Map<string, number>();
  const heights: number[] = [];
  cols.forEach((groups, c) => {
    for (const g of groups) {
      g.rows.sort((a, b) => (a.line ?? 0) - (b.line ?? 0));
      const ys = edges
        .filter((e) => g.rows.some((r) => r.id === e.from || r.id === e.to))
        .map((e) => yOf.get(g.rows.some((r) => r.id === e.from) ? e.to : e.from))
        .filter((v): v is number => v != null);
      g.bary = ys.length ? ys.reduce((a, b) => a + b, 0) / ys.length : 0;
    }
    if (c > 0) groups.sort((a, b) => a.bary - b.bary);
    let y = 0;
    for (const g of groups) {
      g.y = y + LABEL;
      g.h = g.rows.length * ROWH + 10;
      g.rows.forEach((r, i) => yOf.set(r.id, g.y + 5 + i * ROWH + ROWH / 2));
      y = g.y + g.h + GAP;
    }
    heights.push(y - GAP);
  });
  const H = Math.max(...heights) + 20;
  cols.forEach((groups, c) => {
    const off = 10 + (H - 20 - heights[c]) / 2;
    for (const g of groups) {
      g.y += off;
      for (const r of g.rows) yOf.set(r.id, (yOf.get(r.id) ?? 0) + off);
    }
  });
  const parts: string[] = [];
  for (const e of edges) {
    const a = nodes.get(e.from)!, b = nodes.get(e.to)!;
    const x1 = xOf(a.col) + BW, x2 = xOf(b.col), y1 = yOf.get(a.id) ?? 0, y2 = yOf.get(b.id) ?? 0, cc = (x2 - x1) * 0.5;
    parts.push(
      `<path class="edge ${e.ink}" data-from="${esc(e.from)}" data-to="${esc(e.to)}" d="M${x1},${y1} C${x1 + cc},${y1} ${x2 - cc},${y2} ${x2 - 2},${y2}"/>`,
      `<path class="head ${e.ink}" data-from="${esc(e.from)}" data-to="${esc(e.to)}" d="M${x2 - 9},${y2 - 4} L${x2 - 2},${y2} L${x2 - 9},${y2 + 4} Z"/>`,
    );
  }
  cols.forEach((groups, c) => {
    for (const g of groups) {
      const x = xOf(c);
      parts.push(
        `<rect class="bound${g.ink === "app" ? "" : " ext"}" x="${x}" y="${g.y}" width="${BW}" height="${g.h}" rx="9"/>`,
        `<text class="bound-label ${g.ink}" x="${x + 10}" y="${g.y - 7}"><title>${esc(g.module)}</title>${esc(fit(L(labels, g.module), BW - 14, CAPS_W))}</text>`,
      );
      for (const r of g.rows) {
        const y = yOf.get(r.id) ?? 0;
        parts.push(
          `<g class="fn${r.isNew ? " new" : ""}${marks?.get(r.id) ? " " + marks.get(r.id)!.verdict : ""}" data-node="${esc(r.id)}" data-mod="${esc(r.module)}" data-f="${esc(r.label)}" role="button" tabindex="0">`,
          `<rect class="fn-hit" x="${x + 5}" y="${y - 12}" width="${BW - 10}" height="24" rx="5"/>`,
          `<text class="fn-name" x="${x + 13}" y="${y + 4}"><title>${esc(r.module)}.${esc(r.label)}</title>${esc(fit(r.label, BW - 22 - (marks?.get(r.id) ? marks.get(r.id)!.word.length * MARK_W + 18 : r.line != null ? 40 : 0), NAME_W))}</text>`,
          marks?.get(r.id)
            ? `<text class="fn-mark ${marks.get(r.id)!.verdict}" x="${x + BW - 12}" y="${y + 4}" text-anchor="end">${esc(marks.get(r.id)!.word)}</text>`
            : r.line != null ? `<text class="fn-line" x="${x + BW - 12}" y="${y + 4}" text-anchor="end">${r.line}</text>` : "",
          `</g>`,
        );
        if (edges.some((e) => e.to === r.id)) parts.push(`<circle class="pierce" cx="${x}" cy="${y}" r="3.5"/>`);
        if (edges.some((e) => e.from === r.id)) parts.push(`<circle class="pierce" cx="${x + BW}" cy="${y}" r="3.5"/>`);
      }
    }
  });
  return natural(W, H, parts.join(""));
}

/** Every edge on a path through `id` — what leads to it and where it goes. */
export function through(edges: { from: string; to: string }[], id: string): Set<string> {
  const lit = new Set<string>(), seen = new Set<string>();
  const walk = (k: string, fwd: boolean) => {
    if (seen.has((fwd ? ">" : "<") + k)) return;
    seen.add((fwd ? ">" : "<") + k);
    for (const e of edges)
      if ((fwd ? e.from : e.to) === k) {
        lit.add(`${e.from}→${e.to}`);
        walk(fwd ? e.to : e.from, fwd);
      }
  };
  walk(id, true);
  walk(id, false);
  return lit;
}

// ---- module level -------------------------------------------------------------

/**
 * A module-level answer drawn: one node per module, the module asked about on
 * its side — callers on the left of it, what it calls on the right — and a count
 * on each line. No functions inside: that is the zoom a module question asks for.
 */
export function moduleSvg(groups: ModuleGroup[], origin: QOrigin, labels: Labels, out: boolean): string {
  const W = 760, BW = 250, ROW = 34, X_MANY = out ? 440 : 40, X_ONE = out ? 40 : 470;
  const H = Math.max(groups.length * ROW + 30, 90);
  const yOne = H / 2;
  const parts: string[] = [];
  groups.forEach((g, i) => {
    const y = 15 + i * ROW + ROW / 2;
    const [x1, y1, x2, y2] = out ? [X_ONE + BW, yOne, X_MANY, y] : [X_MANY + BW, y, X_ONE, yOne];
    const c = (x2 - x1) * 0.5;
    parts.push(
      `<path class="edge ${g.ink}" data-from="${esc(out ? origin.module : g.module)}" data-to="${esc(out ? g.module : origin.module)}" d="M${x1},${y1} C${x1 + c},${y1} ${x2 - c},${y2} ${x2 - 2},${y2}"/>`,
    );
  });
  groups.forEach((g, i) => {
    const y = 15 + i * ROW + ROW / 2;
    const n = g.sites.length;
    parts.push(
      `<g class="fn" data-node="${esc(g.module)}" data-mod="${esc(g.module)}" data-f="" role="button" tabindex="0">`,
      `<rect class="bound${g.ink === "app" ? "" : " ext"}" x="${X_MANY}" y="${y - 13}" width="${BW}" height="26" rx="7"/>`,
      `<text class="fn-name" x="${X_MANY + 12}" y="${y + 4}"><title>${esc(g.module)}</title>${esc(fit(g.label, BW - 70, 7.6))}</text>`,
      `<text class="fn-line" x="${X_MANY + BW - 10}" y="${y + 4}" text-anchor="end">${n} call${n === 1 ? "" : "s"}</text></g>`,
    );
  });
  const one = L(labels, origin.module);
  parts.push(
    `<g class="fn" data-node="${esc(origin.module)}" data-mod="${esc(origin.module)}" data-f="" role="button" tabindex="0">`,
    `<rect class="bound" x="${X_ONE}" y="${yOne - 15}" width="${BW}" height="30" rx="8" style="stroke-width:2"/>`,
    `<text class="fn-name" x="${X_ONE + 12}" y="${yOne + 4}" style="font-weight:600"><title>${esc(origin.module)}</title>${esc(fit(one, BW - 24, 7.6))}</text></g>`,
  );
  return `<svg class="reach" viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMid meet">${parts.join("")}</svg>`;
}

// ---- a flow's steps -------------------------------------------------------------

/**
 * `signals()` as the chain diagram: one column per hop, each step marked with
 * what it records — a metric, a log, a trace — the quiet ones faint and the blind
 * ones in amber.
 */
export function stepsSvg(items: QItem[], labels: Labels): string {
  const steps = items.filter((i): i is QStep => i.kind === "step");
  if (!steps.length) return "";
  const byId = new Map(steps.map((s) => [fnId(s.module, s.name, s.arity), s]));
  const pseudo: QSite[] = [];
  for (const s of steps) {
    if (!s.parent) continue;
    const p = byId.get(s.parent);
    if (!p) continue;
    pseudo.push({
      kind: "site",
      module: p.module,
      path: p.path,
      rel: p.rel,
      line: p.line,
      caller: { name: p.name, arity: p.arity, line: p.line, end: p.end },
      at: null,
      target: { module: s.module, fun: s.name, arity: s.arity, inProject: true, ink: "app", path: s.path, line: s.line, end: s.end },
      out: true,
      hop: s.hop - 1,
    });
  }
  const marks = new Map(
    steps.map((s) => {
      const kinds = [...new Set(s.signals.map((x) => x.kind))];
      const word = s.verdict === "blind" ? "blind" : s.verdict === "quiet" ? "quiet" : kinds.join(" · ");
      return [fnId(s.module, s.name, s.arity), { word, verdict: s.verdict }];
    }),
  );
  if (!pseudo.length) {
    // One step: nothing calls on.
    const s = steps[0];
    const m = marks.get(fnId(s.module, s.name, s.arity))!;
    return `<svg class="reach" viewBox="0 0 400 70"><g class="fn ${m.verdict}"><rect class="bound" x="20" y="20" width="360" height="30" rx="8"/><text class="fn-name" x="32" y="40">${esc(L(labels, s.module))}.${esc(s.name)}/${s.arity}</text><text class="fn-mark ${m.verdict}" x="368" y="40" text-anchor="end">${esc(m.word)}</text></g></svg>`;
  }
  return chainSvg(pseudo, labels, new Set(), marks);
}

// ---- a cycle --------------------------------------------------------------------

/** The calls making each link of a loop: link `i` runs from module `i` to the next. */
export function cycleLinks(c: QCycle): { from: string; to: string; calls: { site: QCycle["calls"][number]; at: number }[] }[] {
  return c.modules.map((from, i) => {
    const to = c.modules[(i + 1) % c.modules.length];
    return {
      from,
      to,
      calls: c.calls.map((site, at) => ({ site, at })).filter(({ site }) => site.module === from && site.target.module === to),
    };
  });
}

/**
 * One loop of modules, drawn as the Woop draws reach: each module a boundary
 * with the loop's functions inside it, and one arrow per call, from the
 * function making it to the function it calls. The modules stand left to right
 * in the loop's order and each link crosses the gap to the next; the link that
 * closes the loop is drawn in its own colour (`back`), arrows pointing left.
 * With two modules it crosses the same gap the other way — calls going both
 * ways between two boxes is what a loop of two *is*. With more, it cannot
 * cross the boxes between, so it runs back underneath them (with two, that
 * detour read as decoration and hid the point).
 *
 * It was module boxes with the call written on the arrow, and the arrow read as
 * "this module uses that one": that it joined two *functions* was only clear
 * zoomed in, and only for the first call of a link.
 *
 * A function opens its code (`data-fnat="item:call:c|t"` — the caller or the
 * callee of that call); an arrow opens the line of its call (`data-cyc`).
 * `at` is the cycle's index among the answer's items.
 */
export function cycleSvg(c: QCycle, labels: Labels, at = 0): string {
  const n = c.modules.length;
  type R = { id: string; label: string; line: number; ref: string };
  const rows = c.modules.map(() => new Map<string, R>());
  const col = new Map(c.modules.map((m, i) => [m, i]));
  c.calls.forEach((s, j) => {
    const a = col.get(s.module), b = col.get(s.target.module);
    if (a == null || b == null) return;
    if (s.caller) {
      const id = fnId(s.module, s.caller.name, s.caller.arity);
      if (!rows[a].has(id)) rows[a].set(id, { id, label: `${s.caller.name}/${s.caller.arity}`, line: s.caller.line, ref: `${at}:${j}:c` });
    }
    const id = fnId(s.target.module, s.target.fun, s.target.arity);
    if (!rows[b].has(id)) rows[b].set(id, { id, label: `${s.target.fun}/${s.target.arity}`, line: s.target.line ?? 0, ref: `${at}:${j}:t` });
  });
  const cols = rows.map((m) => [...m.values()].sort((x, y) => x.line - y.line));
  const need = Math.max(
    ...cols.flat().map((r) => r.label.length * NAME_W + 30 + 40),
    ...c.modules.map((m) => L(labels, m).length * CAPS_W + 18),
  );
  const BW = Math.round(Math.min(360, Math.max(170, need))), ROWH = 26, GAP = 96, PADX = 56, TOP = 30;
  const xOf = (i: number) => PADX + i * (BW + GAP);
  const yOf = new Map<string, number>();
  const heights = cols.map((rs) => rs.length * ROWH + 10);
  const tallest = Math.max(...heights);
  cols.forEach((rs, i) => {
    // Each boundary centred on the tallest, so a link between a short one and a
    // tall one does not have to climb.
    const top = TOP + (tallest - heights[i]) / 2;
    rs.forEach((r, k) => yOf.set(r.id, top + 5 + k * ROWH + ROWH / 2));
  });
  const closing = n > 2 ? c.calls.filter((s) => s.module === c.modules[n - 1] && s.target.module === c.modules[0]).length : 0;
  const lane0 = TOP + tallest + 26;
  const W = PADX * 2 + n * BW + (n - 1) * GAP, H = closing ? lane0 + (closing - 1) * 9 + 18 : TOP + tallest + 14;
  const marker = (id: string, cls: string) =>
    `<marker id="${id}" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto"><path class="${cls}" d="M0 0 L8 4 L0 8z"/></marker>`;
  const parts: string[] = [`<defs>${marker(`cyc-arr-${at}`, "head-cyc")}${marker(`cyc-back-${at}`, "head-cyc back")}</defs>`];
  let k = 0;
  c.calls.forEach((s, j) => {
    const a = col.get(s.module), b = col.get(s.target.module);
    if (a == null || b == null || !s.caller) return;
    const from = fnId(s.module, s.caller.name, s.caller.arity), to = fnId(s.target.module, s.target.fun, s.target.arity);
    const y1 = yOf.get(from) ?? 0, y2 = yOf.get(to) ?? 0;
    const x1 = xOf(a) + BW, x2 = xOf(b);
    const back = b !== a + 1;
    let d: string;
    if (!back) {
      const cc = (x2 - x1) * 0.5;
      d = `M${x1},${y1} C${x1 + cc},${y1} ${x2 - cc},${y2} ${x2 - 3},${y2}`;
    } else if (n === 2) {
      // Straight back across the gap: from the caller's left edge to the
      // callee's right edge.
      const xa = xOf(a), xb = xOf(b) + BW, cc = (xa - xb) * 0.5;
      d = `M${xa},${y1} C${xa - cc},${y1} ${xb + cc},${y2} ${xb + 3},${y2}`;
    } else {
      // Back to the start: out to the right, under every boundary, and in from
      // the left — each call of this link on a lane of its own.
      const yl = lane0 + k++ * 9;
      d = `M${x1},${y1} C${x1 + 40},${y1} ${x1 + 40},${yl} ${x1 + 10},${yl} L${x2 - 10},${yl} C${x2 - 40},${yl} ${x2 - 40},${y2} ${x2 - 3},${y2}`;
    }
    const title = `${s.module}.${s.caller.name}/${s.caller.arity} → ${s.target.module}.${s.target.fun}/${s.target.arity} — the call at ${s.rel}:${s.line}`;
    parts.push(
      `<path class="edge cyc${back ? " back" : ""}" data-from="${esc(from)}" data-to="${esc(to)}" marker-end="url(#cyc-${back ? "back" : "arr"}-${at})" d="${d}"/>`,
      `<path class="edge-hit" data-cyc="${at}:${j}" d="${d}"><title>${esc(title)}</title></path>`,
    );
  });
  cols.forEach((rs, i) => {
    const x = xOf(i), m = c.modules[i];
    const top = TOP + (tallest - heights[i]) / 2;
    parts.push(
      `<rect class="bound" x="${x}" y="${top}" width="${BW}" height="${heights[i]}" rx="9"/>`,
      `<text class="bound-label app" x="${x + 10}" y="${top - 7}"><title>${esc(m)}</title>${esc(fit(L(labels, m), BW - 14, CAPS_W))}</text>`,
    );
    for (const r of rs) {
      const y = yOf.get(r.id) ?? 0;
      parts.push(
        `<g class="fn" data-node="${esc(r.id)}" data-fnat="${r.ref}" role="button" tabindex="0">`,
        `<rect class="fn-hit" x="${x + 5}" y="${y - 12}" width="${BW - 10}" height="24" rx="5"/>`,
        `<text class="fn-name" x="${x + 13}" y="${y + 4}"><title>${esc(r.id)} — open it</title>${esc(fit(r.label, BW - 62, NAME_W))}</text>`,
        r.line ? `<text class="fn-line" x="${x + BW - 12}" y="${y + 4}" text-anchor="end">${r.line}</text>` : "",
        `</g>`,
      );
    }
  });
  return natural(W, H, parts.join("")).replace('<svg class="reach"', '<svg class="reach ring"');
}
