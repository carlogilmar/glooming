// The ```lgtm:deps block: what this module reaches outside itself.
//
// Ported from `mockup/deps.html`, which is the visual contract — if this drifts
// from that file, that file is right.
//
// The concept is a boundary, not a graph. A node-link diagram of one file's
// dependencies is always a star: one hub, N leaves, identical topology every
// time, so the picture carries no information. Instead the module is drawn as a
// closed shape with its functions inside in source order, and the only lines
// drawn are the ones that pierce the boundary. A self-contained module reads as
// calm and closed; an entangled one reads as a sea urchin. Functions that reach
// nothing stay silent, and that silence is information too.
//
// Layout is deterministic — outside anchors are ordered by the barycentre of
// their callers, the classic crossing-reduction heuristic — so the same doc
// always renders the same picture. No force simulation, no jitter.

import type { ModuleInfo } from "$lib/ipc";
import { shortModule } from "$lib/fileset";
import { displaySig } from "$lib/select";

export type DepKind = "app" | "lib" | "std";

export interface RemoteFn {
  name: string;
  callers: string[];
  y?: number;
}

export interface Dep {
  module: string;
  kind: DepKind;
  functions: RemoteFn[];
  bary?: number;
  y?: number;
}

const KIND_LABEL: Record<DepKind, string> = {
  app: "your app",
  lib: "library",
  std: "stdlib",
};

function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) =>
    c === "&" ? "&amp;" : c === "<" ? "&lt;" : c === ">" ? "&gt;" : "&quot;",
  );
}

/**
 * Two levels, by indent:
 *
 *     MyApp.Repo : app
 *       insert/1 : create_user/1
 *       get/2    : get_user/1, get_user!/1
 */
export function parseDeps(body: string): Dep[] {
  const deps: Dep[] = [];

  for (const raw of body.split("\n")) {
    if (!raw.trim() || raw.trim().startsWith("#")) continue;
    const colon = raw.indexOf(":");
    if (colon < 1) continue;

    const label = raw.slice(0, colon).trim();
    const value = raw.slice(colon + 1).trim();
    if (!label) continue;

    // Indent decides the level: four spaces or more is a remote function.
    const indent = raw.length - raw.trimStart().length;
    if (indent >= 4 && deps.length) {
      deps[deps.length - 1].functions.push({
        name: label,
        callers: value ? value.split(",").map((c) => c.trim()).filter(Boolean) : [],
      });
    } else {
      const kind = (["app", "lib", "std"] as const).find((k) => value.startsWith(k)) ?? "lib";
      deps.push({ module: label, kind, functions: [] });
    }
  }

  return deps.filter((d) => d.functions.length);
}

const W = 1000;
const BOX = { x: 40, y: 44, w: 360 };
const OUT_X = 620;
const DOT_X = OUT_X - 18;
/** Vertical pitch of one local function row. */
const ROW = 62;

/**
 * Draw the boundary.
 *
 * Isolating narrows the picture to one question, from **either** side:
 *
 * - `isolate` is a `Module.name` from the outside column — *where is this used?*
 *   The module is drawn with only the functions that call it, and only the lines
 *   that reach it.
 * - `only` is a local `name/arity` — *what does this touch?* The boundary holds
 *   that one function, and the outside column holds only what it reaches.
 *
 * Both re-run the layout rather than hiding rows: hiding leaves the survivors at
 * their old `y`, so the box keeps its full height and the lines point into the
 * gaps where the others used to be.
 */
export function renderDeps(
  body: string,
  module: ModuleInfo | null,
  isolate?: string | null,
  only?: string | null,
): string {
  const deps = parseDeps(body);
  if (!deps.length) {
    return `<div class="lgtm-deps empty">Empty reach block — re-seed this doc, or write <code>MyApp.Repo : app</code> rows here.</div>`;
  }

  // The left column is the module's own functions in source order. It comes
  // from the outline rather than the block: the block records the edges, and
  // listing every local function a fourth time would be noise.
  // Who calls the isolated function. Read off the block, which is where the
  // edges live — the outline knows the functions, never the call sites.
  const callers = isolate
    ? new Set(
        deps.flatMap((d) =>
          d.functions
            .filter((fn) => `${d.module}.${fn.name}` === isolate)
            .flatMap((fn) => fn.callers),
        ),
      )
    : null;

  // Isolating narrows BOTH columns. The outside stack was left whole at first, on
  // the grounds that it is what you pick the next question from — but a boundary
  // drawn to answer "who calls `Repo.insert/1`" with eleven other names still on
  // the right is answering it while pointing somewhere else. Picking the next
  // question is what leaving the isolate is for, and there are three ways to do
  // that.
  const view = isolate
    ? deps
        .map((d) => ({
          ...d,
          functions: d.functions.filter((fn) => `${d.module}.${fn.name}` === isolate),
        }))
        .filter((d) => d.functions.length)
    : only
      ? // The mirror image: keep only what this one function calls, so the outside
        // column answers the question the left-hand click asked.
        deps
          .map((d) => ({ ...d, functions: d.functions.filter((fn) => fn.callers.includes(only)) }))
          .filter((d) => d.functions.length)
      : deps;

  const locals = [
    ...(module?.functions ?? []).map((f) => ({ key: `${f.name}/${f.arity}`, sig: displaySig(f), line: f.line, end: 0 })),
    // An Ash resource's reach is written in its macros, not its functions: each
    // entry that names a module outside (`create :plan`) is a row of its own,
    // selecting its whole span when clicked.
    ...(module?.places ?? []).map((p) => ({ key: p.key, sig: p.label, line: p.line, end: p.end })),
  ]
    .sort((a, b) => a.line - b.line)
    /**
     * `key` is the function's IDENTITY; `sig` is how it is drawn.
     *
     * They differ for exactly one shape, and that shape shipped a bug: a function
     * with default arguments displays as `decode_message/1..2`, while Rust records
     * a call site's caller as `Def::signature()` — plain `name/arity`. Every edge
     * whose caller had default args therefore failed to find its local, was
     * dropped by `if (!local) continue`, and the remote function it called was
     * drawn in the outside column **with no line at all** — a dependency that
     * looks unused while the call is right there in the source.
     *
     * The identity of a default-arg function is its top arity, which is what Rust
     * writes, so that is what the lookups use. Only the label ranges.
     */
    .map((f) => ({ ...f, y: 0, pure: true }))
    .filter((f) => !callers || callers.has(f.key))
    // Isolating from the left: one function, and nothing else inside the box.
    .filter((f) => !only || f.key === only);

  if (!locals.length) {
    // With an isolate set this means the block names a caller the outline does
    // not have — a stale block, or a function since renamed. Say so rather than
    // drawing an empty box.
    if (isolate)
      return `<div class="lgtm-deps empty">Nothing in this file calls <code>${esc(isolate)}</code> any more.</div>`;
    if (only)
      return `<div class="lgtm-deps empty"><code>${esc(only)}</code> is not in this file any more.</div>`;
    return `<div class="lgtm-deps empty">No outline for this file, so there is nothing to draw the reach against.</div>`;
  }

  const index = new Map(locals.map((f, i) => [f.key, i]));

  // Order the outside by the average position of its callers, so lines stay
  // roughly parallel instead of crossing.
  for (const d of view) {
    const idx = d.functions.flatMap((fn) => fn.callers.map((c) => index.get(c) ?? 0));
    d.bary = idx.length ? idx.reduce((a, b) => a + b, 0) / idx.length : Number.MAX_SAFE_INTEGER;
  }
  view.sort((a, b) => (a.bary ?? 0) - (b.bary ?? 0));

  // **Both** columns decide the height. Sizing from the local functions alone
  // meant a small file with many aliases produced a stack taller than the
  // viewBox, and centring it then pushed the top and the bottom outside — where
  // SVG simply clips them, with nothing to say it had happened.
  const localsH = ROW * Math.max(locals.length - 1, 1) + 68;
  const stackH = view.reduce((h, d) => h + 22 + d.functions.length * 19 + 16, 0) - 16;
  const H = Math.max(320, 88 + Math.max(localsH, stackH));
  const boxH = H - 88;

  // Each column keeps its natural spacing and is centred in whatever height the
  // other one forced — so a short list never gets stretched thin across a tall
  // diagram just because the opposite column is long.
  const localsTop = BOX.y + (boxH - (localsH - 68)) / 2;
  locals.forEach((f, i) => {
    f.y = localsTop + i * ROW;
  });

  let y = BOX.y + (boxH - stackH) / 2 + 8;
  for (const d of view) {
    d.y = y;
    y += 22;
    for (const fn of d.functions) {
      fn.y = y;
      y += 19;
    }
    y += 16;
  }

  const edges: { from: string; to: string; kind: DepKind; y1: number; y2: number }[] = [];
  for (const d of view) {
    for (const fn of d.functions) {
      // Only the lines that reach the isolated function. Keeping a caller's
      // *other* calls would put back most of what isolating removed.
      if (isolate && `${d.module}.${fn.name}` !== isolate) continue;
      if (only && !fn.callers.includes(only)) continue;
      for (const c of fn.callers) {
        const local = locals[index.get(c) ?? -1];
        if (!local) continue;
        local.pure = false;
        edges.push({ from: c, to: `${d.module}.${fn.name}`, kind: d.kind, y1: local.y, y2: fn.y ?? 0 });
      }
    }
  }

  /**
   * Isolating *is* a selection, so the picture wears the selected state: the svg
   * gets `focusing`, and every edge it drew is `lit`. Without this the isolate
   * view drew its lines dead — the travelling dash only runs on
   * `svg.focusing .edge.lit`, so narrowing to one question silently removed the
   * one animation that says which way the calls go.
   */
  const narrowed = !!isolate || !!only;

  const parts: string[] = [];

  /**
   * Arrival order, carried on the markup so CSS can stagger it.
   *
   * The picture assembles the way you read it: the boundary, then what is inside
   * it top to bottom, then what lies beyond, and the connections last — a line
   * cannot arrive before both ends of it exist. Capped for the same reason the
   * surface table's cascade is: a long stack must not turn a glance into a wait.
   */
  const STAGGER_CAP = 12;
  let step = 0;
  const at = () => `style="--i:${Math.min(step++, STAGGER_CAP)}"`;

  parts.push(
    `<rect class="bound" x="${BOX.x}" y="${BOX.y}" width="${BOX.w}" height="${boxH}" rx="10"/>`,
    // The module's own name. A nested one is mostly the path to the file, which
    // the diagram has no room for and which says nothing you don't know.
    `<text class="bound-label" x="${BOX.x + 14}" y="${BOX.y - 10}">` +
      `<title>${esc(module?.name ?? "")}</title>${esc(shortModule(module?.name ?? ""))}</text>`,
  );

  // Edges first, so labels sit on top of them.
  for (const e of edges) {
    const x1 = BOX.x + BOX.w;
    const c = (DOT_X - x1) * 0.55;
    parts.push(
      `<path class="edge ${e.kind}${narrowed ? " lit" : ""}" data-from="${esc(e.from)}" data-to="${esc(e.to)}" stroke-width="2"` +
        // Every edge shares the last index: they are one gesture, drawn once the
        // things they join are all there.
        ` style="--i:${STAGGER_CAP + 1}"` +
        ` d="M${x1},${e.y1} C${x1 + c},${e.y1} ${DOT_X - c},${e.y2} ${DOT_X},${e.y2}"/>`,
    );
    // An arrowhead, hidden until reduced motion is on. The travelling dash is
    // what says the call goes *outward*; without motion something else has to
    // carry that, and a static picture with no direction is the thing this whole
    // block exists to avoid.
    parts.push(
      `<path class="head ${e.kind}${narrowed ? " lit" : ""}" data-from="${esc(e.from)}" data-to="${esc(e.to)}"` +
        ` d="M${DOT_X - 9},${e.y2 - 4} L${DOT_X - 2},${e.y2} L${DOT_X - 9},${e.y2 + 4} Z"/>`,
    );
  }

  for (const f of locals) {
    // The puncture belongs to its function, so it arrives with it rather than
    // ahead of everything on a zero delay.
    const fi = at();
    parts.push(
      // `data-fn` is the identity, because hovering matches it against an edge's
      // `data-from`; `data-sig` is the display form, because clicking matches it
      // against `focus.sig`. They are the same string for every function without
      // default arguments, which is why one field did the work of two until one
      // turned up that had them.
      `<g class="fn${f.pure ? " pure" : ""}${f.key === only ? " on" : ""}${narrowed ? " lit" : ""}" ${fi} data-fn="${esc(f.key)}" data-sig="${esc(f.sig)}" data-line="${f.line}"${f.end ? ` data-end="${f.end}"` : ""} role="button" tabindex="0">`,
      `<rect class="fn-hit" x="${BOX.x + 6}" y="${f.y - 13}" width="${BOX.w - 12}" height="26" rx="5"/>`,
      `<text class="fn-name" x="${BOX.x + 18}" y="${f.y + 4}">${esc(f.sig)}</text>`,
      `<text class="fn-line" x="${BOX.x + BOX.w - 18}" y="${f.y + 4}" text-anchor="end">${f.line}</text>`,
      `</g>`,
    );
    // The puncture, only where something actually leaves.
    if (!f.pure) {
      parts.push(`<circle class="pierce" ${fi} cx="${BOX.x + BOX.w}" cy="${f.y}" r="3.5"/>`);
    }
  }

  for (const d of view) {
    // Shortened for the same reason as the boundary — and the kind label is
    // offset from the *drawn* width, not the full name's, or it lands in the
    // middle of nowhere.
    const shown = shortModule(d.module);
    // One index for the name and its kind label: they are one label in two
    // pieces, and arriving separately would read as a stutter.
    const mi = at();
    parts.push(
      `<text class="mod-name ${d.kind}" ${mi} x="${OUT_X}" y="${(d.y ?? 0) + 4}">` +
        `<title>${esc(d.module)}</title>${esc(shown)}</text>`,
      `<text class="mod-kind" ${mi} x="${OUT_X + shown.length * 7.3 + 12}" y="${(d.y ?? 0) + 4}">${KIND_LABEL[d.kind]}</text>`,
    );
    for (const fn of d.functions) {
      parts.push(
        // `lit` while narrowed: `svg.focusing` dims every outside name to 30% and
        // brings back only the lit ones, which is right when one function is
        // *hovered* inside a full picture and wrong here — everything still drawn
        // is the answer, so everything still drawn stays legible.
        `<g class="rfn${`${d.module}.${fn.name}` === isolate ? " on" : ""}${narrowed ? " lit" : ""}" ${at()} data-to="${esc(`${d.module}.${fn.name}`)}" data-callers="${esc(fn.callers.join("|"))}" role="button" tabindex="0">`,
        `<rect class="rfn-hit" x="${DOT_X - 8}" y="${(fn.y ?? 0) - 11}" width="330" height="22" rx="5"/>`,
        `<circle class="dot ${d.kind}" cx="${DOT_X}" cy="${fn.y ?? 0}" r="3"/>`,
        // The hit on arrival. A ring of its own rather than growing the dot,
        // so nothing has to animate `r` — `transform` on a fill-box origin is
        // the safe way to scale an SVG circle.
        `<circle class="arrival" data-to="${esc(`${d.module}.${fn.name}`)}"` +
          ` cx="${DOT_X}" cy="${fn.y ?? 0}" r="3.5"/>`,
        `<text class="rfn-name" x="${DOT_X + 14}" y="${(fn.y ?? 0) + 4}">${esc(fn.name)}</text>`,
        `</g>`,
      );
    }
  }

  const reaching = new Set(edges.map((e) => e.from)).size;
  const rest = isolate
    ? `${esc(isolate)} · called by ${locals.length} ` +
      `${locals.length === 1 ? "function" : "functions"} here · ` +
      `${edges.length} ${edges.length === 1 ? "call site" : "call sites"}`
    : only
      ? `${esc(only)} · reaches ${view.length} ` +
        `${view.length === 1 ? "module" : "modules"} · ` +
        `${edges.length} ${edges.length === 1 ? "call site" : "call sites"}`
      : `${reaching} of ${locals.length} ${locals.length === 1 ? "function reaches" : "functions reach"} outside · ` +
      `${view.length} ${view.length === 1 ? "module" : "modules"} · ` +
      `${edges.length} ${edges.length === 1 ? "call site" : "call sites"}`;

  return (
    `<div class="lgtm-deps" data-rest="${esc(rest)}">` +
    `<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMid meet" role="img"` +
    ` aria-label="What ${esc(module?.name ?? "this module")} reaches outside itself"` +
    `${narrowed ? ' class="focusing"' : ""}>${parts.join("")}</svg>` +
    `<div class="readout"><span class="muted">${esc(rest)}</span></div>` +
    `</div>`
  );
}
