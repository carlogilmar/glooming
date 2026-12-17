<script lang="ts">
  // One Gloom-lang query in a gloom: ▶, the editor, `?`, ×; under it one line —
  // how much came back, live or edited, List / Graph — and then the answer.
  // `mockup/ask.html` is the contract; IMPLEMENTATION_PLAN.md §12 the reasoning.
  //
  // The gloom stores the QUESTION (a ```query fence) and never the answer, so it
  // runs when it mounts and again whenever the project model moves — a gloom is
  // never out of date. Everything about the language — colours, completion,
  // the steps, the answer — comes from Rust (`src-tauri/src/query/`); this
  // component only draws it.
  //
  // Mounted by DocPane into the note's rendered HTML (`mount()`), and moved, not
  // remounted, when the note re-renders, so a pin or a half-typed query
  // survives the note changing around it.
  import { onMount, tick, untrack } from "svelte";
  import * as ipc from "$lib/ipc";
  import type { Answer, QItem, QOption, QToken, QSite, QStep, QTest, QModule, StepDoc } from "$lib/ipc";
  import { model } from "$lib/stores/model.svelte";
  import { focus, type Span } from "$lib/stores/focus.svelte";
  import {
    chainSvg,
    cycleLinks,
    cycleSvg,
    deep,
    fnId,
    keyOf,
    listRows,
    callerOf,
    moduleGroups,
    moduleSvg,
    pinOf,
    reachSvg,
    stepsSvg,
    targetFn,
    through,
    treeRows,
    type Row,
  } from "$lib/queryGraph";
  import GloomLangGuide from "$lib/components/GloomLangGuide.svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";

  type Form = "list" | "graph";

  let {
    query,
    form = "list",
    autofocus = false,
    onchange,
    onremove,
    onopen,
  }: {
    query: string;
    form?: Form;
    autofocus?: boolean;
    /** The query was run, or its form changed — store it in the note. */
    onchange: (query: string, form: Form) => void;
    onremove: () => void;
    /** Show this in the code pane. */
    onopen: (path: string, spans: Span[], sig: string, related?: Span[]) => void;
  } = $props();

  // The component owns its query once mounted: the note is told on ▶.
  let text = $state(untrack(() => query));
  let ran = $state(untrack(() => query));
  let shape = $state<Form>(untrack(() => form));
  let answer = $state.raw<Answer | null>(null);
  let fresh = $state.raw<Set<string>>(new Set());
  let tokens = $state.raw<QToken[]>([]);
  let options = $state.raw<QOption[]>([]);
  let kindAt = $state<string | null>(null);
  let sel = $state(0);
  let menuX = $state(0);
  let menuY = $state(0);
  let helpOpen = $state(false);
  let guideOpen = $state(false);
  let pin = $state<string | null>(null);
  let hover = $state<string | null>(null);

  // Bookkeeping only this component reads — plain, never $state.
  let start = 0;
  let seq = 0;
  let prev: Set<string> | null = null;
  let chW = 0;

  let ta = $state<HTMLTextAreaElement | null>(null);
  let edEl = $state<HTMLDivElement | null>(null);
  let graphEl = $state<HTMLDivElement | null>(null);
  let root = $state<HTMLDivElement | null>(null);

  const dirty = $derived(!!ran.trim() && text !== ran);
  /**
   * Being typed in. Otherwise the query shows COMPACT — one line, each name as
   * its shortest unique form with the full one in a tooltip, the note's chip
   * rule: `CommonStages.decode_message/2 |> called_by()`. Written out in full
   * (`ImpactPipeline.Shared.CommonStages.decode_message/2`) it wrapped and broke
   * the moment the pane got narrow. The text stored is always the full name.
   */
  let typing = $state(untrack(() => autofocus || !query.trim()));
  const collapsed = $derived(focus.reading);
  const projectPath = $derived(model.path);

  // ---- running -------------------------------------------------------------

  // Reads the model's generation and `ran`; writes `answer` (through `take`, in
  // a promise — not a tracked read).
  $effect(() => {
    const p = model.path;
    const g = model.generation;
    const q = ran;
    if (!p || !q.trim() || !g) {
      untrack(() => (answer = null));
      return;
    }
    let live = true;
    ipc.runQuery(p, q).then((a) => live && take(a)).catch(() => {});
    return () => {
      live = false;
    };
  });

  function take(a: Answer) {
    const keys = new Set(a.items.map(keyOf));
    fresh = prev ? new Set([...keys].filter((k) => !prev!.has(k))) : new Set();
    prev = keys;
    // A pin outlives a code change only if what it pinned is still there.
    if (pin && !a.items.some((i) => pinOf(i) === pin || keyOf(i) === pin) && a.origin && fnId(a.origin.module, a.origin.fun ?? "", a.origin.arity ?? 0) !== pin) pin = null;
    answer = a;
  }

  function run() {
    ran = text;
    menuClose();
    onchange(text, shape);
  }

  function setShape(f: Form) {
    shape = f;
    onchange(ran || text, f);
  }

  // ---- the editor ----------------------------------------------------------

  /** The query, one line, names shortened — see `typing`. */
  const compact = $derived.by(() => {
    const lab = answer?.labels ?? {};
    let out = "";
    let last = 0;
    let first = true;
    for (const t of tokens) {
      if (t.start < last || t.end > text.length) continue;
      out += esc(text.slice(last, t.start).replace(/\s+/g, " "));
      const word = text.slice(t.start, t.end);
      let shown = word;
      const inWithin = /within\(\s*$/.test(text.slice(0, t.start));
      if (t.kind === "ref" && !inWithin) {
        const m = word.match(/^([A-Z]\w*(?:\.[A-Z]\w*)*)(.*)$/);
        if (m) shown = (lab[m[1]] ?? m[1].split(".").pop()) + m[2];
      }
      // The thing the query starts from is a reference like a chip in prose:
      // clicking it opens its code. Only the first name — a `within(…)` part of
      // the app is a namespace, not somewhere to go.
      const src = t.kind === "ref" && !inWithin && first && !t.bad;
      if (t.kind === "ref" && !inWithin) first = false;
      const title = src ? ` title="${esc(word)} — open the code"` : shown !== word ? ` title="${esc(word)}"` : "";
      out += `<span class="t-${t.kind}${t.bad ? " bad" : ""}${src ? " go" : ""}"${title}>${esc(shown)}</span>`;
      last = t.end;
    }
    return out + esc(text.slice(last).replace(/\s+/g, " "));
  });

  /** The query's own reference, clicked: its code, as a chip in prose opens it. */
  function openOrigin(): boolean {
    const o = answer?.origin;
    if (!o?.path) return false;
    if (o.fun && o.line && o.end) onopen(o.path, [{ start: o.line, end: o.end }], fnId(o.module, o.fun, o.arity ?? 0));
    else onopen(o.path, [], o.module);
    return true;
  }

  function onCompactClick(e: MouseEvent) {
    if ((e.target as Element).closest(".go") && openOrigin()) return;
    void edit();
  }

  async function edit() {
    if (collapsed) return;
    typing = true;
    await tick();
    ta?.focus();
    ta?.setSelectionRange(text.length, text.length);
  }

  const esc = (s: string) => s.replace(/[&<>"]/g, (c) => (c === "&" ? "&amp;" : c === "<" ? "&lt;" : c === ">" ? "&gt;" : "&quot;"));

  /** The mirror under the textarea: the same text, with names as badges. */
  const painted = $derived.by(() => {
    let out = "";
    let last = 0;
    for (const t of tokens) {
      if (t.start < last || t.end > text.length) continue;
      out += esc(text.slice(last, t.start));
      out += `<span class="t-${t.kind}${t.bad ? " bad" : ""}">${esc(text.slice(t.start, t.end))}</span>`;
      last = t.end;
    }
    return out + esc(text.slice(last)) + "\n";
  });

  // Reads `text`; writes the textarea's height, never state.
  $effect(() => {
    text;
    typing;
    if (!ta) return;
    ta.style.height = "auto";
    ta.style.height = `${ta.scrollHeight}px`;
  });

  // Badges depend on the model: colour again when it moves.
  $effect(() => {
    model.generation;
    untrack(() => void analyze(false));
  });

  async function analyze(openMenu: boolean) {
    const p = projectPath;
    if (!p) return;
    const n = ++seq;
    const caret = ta?.selectionStart ?? text.length;
    const a = await ipc.analyzeQuery(p, text, caret).catch(() => null);
    if (!a || n !== seq) return;
    tokens = a.tokens;
    kindAt = a.kind;
    if (!openMenu) return;
    options = a.options;
    start = a.start;
    sel = 0;
    if (options.length) placeMenu();
  }

  /** Under the caret: the editor is monospace, so a column is a width. */
  function placeMenu() {
    if (!edEl) return;
    if (!chW) {
      const s = document.createElement("span");
      s.style.cssText = "position:absolute;visibility:hidden;white-space:pre;font:inherit";
      s.textContent = "M".repeat(40);
      edEl.appendChild(s);
      chW = s.getBoundingClientRect().width / 40 || 7.8;
      s.remove();
    }
    const lines = text.slice(0, start).split("\n");
    const col = lines[lines.length - 1].length;
    const width = edEl.clientWidth - 12;
    const cols = Math.max(1, Math.floor(width / chW));
    const visual = lines.slice(0, -1).reduce((n, l) => n + Math.max(1, Math.ceil(l.length / cols)), 0) + Math.floor(col / cols);
    menuY = edEl.offsetTop + 3 + (visual + 1) * 22 + 2;
    menuX = Math.min(edEl.offsetLeft + 6 + (col % cols) * chW, (root?.clientWidth ?? 600) - 320);
  }

  function menuClose() {
    options = [];
  }

  async function accept(i: number) {
    const o = options[i];
    if (!o || !ta) return;
    const caret = ta.selectionStart;
    text = text.slice(0, start) + o.insert + text.slice(caret);
    const at = start + o.insert.length - o.back;
    await tick();
    ta.focus();
    ta.setSelectionRange(at, at);
    if (o.reopen) void analyze(true);
    else {
      menuClose();
      void analyze(false);
    }
  }

  function onKey(e: KeyboardEvent) {
    // ⌘R runs while you are typing a query — read mode's key, which a query
    // being written has no use for — and ⌘↵ as before.
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "r") {
      e.preventDefault();
      e.stopPropagation();
      run();
      return;
    }
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      run();
      return;
    }
    if (options.length) {
      if (e.key === "ArrowDown") return (e.preventDefault(), (sel = (sel + 1) % options.length));
      if (e.key === "ArrowUp") return (e.preventDefault(), (sel = (sel - 1 + options.length) % options.length));
      if (e.key === "Tab" || e.key === "Enter") return (e.preventDefault(), void accept(sel));
      if (e.key === "Escape") return (e.preventDefault(), e.stopPropagation(), menuClose());
    }
    if (e.key === "Tab") e.preventDefault();
    if (e.key === "Escape") ta?.blur();
    // Typing is not for the note around it: the note takes Enter and Space as
    // "select this", which would swallow them here. ⌘-keys still reach the shell.
    if (!(e.metaKey || e.ctrlKey)) e.stopPropagation();
  }

  onMount(() => {
    if (autofocus && ta) {
      ta.focus();
      void analyze(true);
    }
    void ipc.gloomLang().then((s) => (steps = s)).catch(() => {});
  });

  // ---- the answer ----------------------------------------------------------

  let steps = $state.raw<StepDoc[]>([]);
  const items = $derived(answer?.items ?? []);
  const labels = $derived(answer?.labels ?? {});
  const many = $derived(
    !!answer?.kind && ["sites", "modules", "functions", "tests", "cycles", "steps"].includes(answer.kind),
  );
  /** A module went into called_by() / reaches(): read by the modules on the other end. */
  const byModule = $derived(answer?.level === "module" && answer.kind === "sites");
  const groups = $derived(byModule ? moduleGroups(items, labels) : []);
  const outward = $derived(items[0]?.kind === "site" && items[0].out);
  const graphable = $derived(
    items.length > 0 &&
      (answer?.kind === "steps" ||
        answer?.kind === "cycles" ||
        (byModule && !!answer?.origin) ||
        (!!answer?.origin && (answer.kind === "sites" || answer.kind === "modules") && items[0].kind !== "fn")),
  );
  const rows = $derived<Row[]>(answer?.kind === "verdict" || !deep(items) ? listRows(items, labels) : treeRows(items, labels));
  /**
   * A module's functions, as the Woop's surface draws them: two columns, public
   * and private, a table each — the name you scan and the line you go to, with
   * tabular figures so the digits stack. Not grouped one under the other: side by
   * side, the shape of the module (all public? mostly helpers?) is a glance.
   * A list of functions from across the project stays one list.
   */
  type SurfaceRow = { r: Row; name: string; arity: string; line: number };
  const surface = $derived.by(() => {
    if (answer?.kind !== "functions" || answer.shape || !answer.origin || answer.origin.fun) return null;
    const cols: { public: SurfaceRow[]; private: SurfaceRow[] } = { public: [], private: [] };
    for (const r of rows) {
      const it = r.at != null ? items[r.at] : null;
      if (it?.kind !== "fn") continue;
      cols[it.private ? "private" : "public"].push({ r, name: it.name, arity: `/${it.arity}`, line: it.line });
    }
    return cols;
  });

  const svg = $derived.by(() => {
    if (shape !== "graph" || !graphable || !answer) return "";
    if (answer.kind === "steps") return stepsSvg(shownSteps, labels);
    if (answer.kind === "cycles") return items.map((c, at) => (c.kind === "cycle" ? cycleSvg(c, labels, at) : "")).join("");
    if (!answer.origin) return "";
    if (byModule) return moduleSvg(groups, answer.origin, labels, outward);
    return deep(items) ? chainSvg(items, labels, fresh) : reachSvg(items, answer.origin, labels, fresh);
  });

  // The new answers' own rows.
  const tests = $derived(items.filter((i): i is QTest => i.kind === "test"));
  /** Tests by file, then describe — the shape a suite is written in. */
  const testFiles = $derived.by(() => {
    const files = new Map<string, { rel: string; describes: Map<string, { t: QTest; at: number }[]> }>();
    items.forEach((it, at) => {
      if (it.kind !== "test") return;
      let f = files.get(it.rel);
      if (!f) files.set(it.rel, (f = { rel: it.rel, describes: new Map() }));
      const d = it.describe ?? "";
      if (!f.describes.has(d)) f.describes.set(d, []);
      f.describes.get(d)!.push({ t: it, at });
    });
    return [...files.values()];
  });
  const stepsOf = $derived(items.filter((i): i is QStep => i.kind === "step"));
  /**
   * A flow's steps as the tree the code calls them in — and, unless asked for
   * all, only what records something or is blind, with the steps on the way to
   * them. Eighty steps of which fifty record nothing and lead to nothing that
   * does was a list to wade through; the quiet ones that remain are the path.
   */
  let allSteps = $state(false);
  const stepById = $derived(new Map(stepsOf.map((x) => [fnId(x.module, x.name, x.arity), x])));
  const stepPath = $derived.by(() => {
    const keep = new Set<string>();
    for (const x of stepsOf) {
      if (x.verdict === "quiet") continue;
      let id: string | null = fnId(x.module, x.name, x.arity);
      while (id && !keep.has(id)) {
        keep.add(id);
        id = stepById.get(id)?.parent ?? null;
      }
    }
    return keep;
  });
  const shownSteps = $derived(
    allSteps || !stepPath.size ? stepsOf : stepsOf.filter((x) => stepPath.has(fnId(x.module, x.name, x.arity))),
  );
  /** A step's module is said only where it changes from its caller's. */
  const sameModule = (x: QStep) => !!x.parent && stepById.get(x.parent)?.module === x.module;
  const kindsOf = (x: QStep) => {
    const n = new Map<string, number>();
    for (const g of x.signals) n.set(g.kind, (n.get(g.kind) ?? 0) + 1);
    return [...n];
  };
  const withCallbacks = $derived(answer?.kind === "modules" && items.some((i) => i.kind === "module" && !!i.callbacks));
  let openGroups = $state<Set<string>>(new Set());
  const toggleGroup = (m: string) => {
    const next = new Set(openGroups);
    if (next.has(m)) next.delete(m);
    else next.add(m);
    openGroups = next;
  };
  const short = (m: string) => labels[m] ?? m;
  const fileOf = (rel: string) => rel.slice(rel.lastIndexOf("/") + 1);
  const sigWord = (k: string, level: string | null) => (k === "log" ? `log · ${level ?? "log"}` : k);
  const stepWhy = (st: QStep) =>
    st.verdict === "visible"
      ? `${st.module}.${st.name}/${st.arity} records:\n${st.signals.map((x) => `· ${sigWord(x.kind, x.level)} — ${x.text}`).join("\n")}${st.outside.length ? `\nand calls outside the app: ${st.outside.join(", ")}` : ""}`
      : st.verdict === "blind"
        ? `Records nothing, and calls outside the app (${st.outside.join(", ")}) — if that is slow or fails, nothing says so`
        : "Records nothing, but only passes work on inside the app";

  const count = $derived.by(() => {
    if (!answer || answer.status !== "ok") return "";
    if (answer.kind === "verdict") return answer.holds ? "✓ holds" : "✗ broken";
    const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
    if (answer.kind === "tests") {
      const direct = tests.filter((t) => t.hop === 1).length;
      return `${plural(tests.length, "test")}${answer.depth > 1 && tests.length ? ` · ${direct} call it directly` : ""}`;
    }
    if (answer.kind === "cycles") return items.length ? plural(items.length, "cycle") : "no cycles";
    if (answer.kind === "steps") {
      const by = (v: string) => stepsOf.filter((x) => x.verdict === v).length;
      return `${plural(stepsOf.length, "step")} · ${by("visible")} visible · ${by("quiet")} quiet · ${plural(by("blind"), "blind spot")}`;
    }
    if (byModule) return `${plural(groups.length, "module")} · ${plural(groups.reduce((n, g) => n + g.sites.length, 0), "call")}`;
    if (answer.shape === "untested" && answer.total != null) return `${items.length} of ${answer.total} public functions`;
    if (withCallbacks) {
      const incomplete = items.filter((i) => i.kind === "module" && i.callbacks?.some((c) => c.line == null)).length;
      return `${plural(items.length, "module")}${incomplete ? ` · ${incomplete} incomplete` : ""}`;
    }
    if (answer.kind === "fnref" || answer.kind === "modref") return answer.kind === "fnref" ? "a function" : "a module";
    const n = items.length;
    const w = { sites: ["site", "sites"], modules: ["module", "modules"], functions: ["function", "functions"] }[answer.kind as "sites"] ?? ["", ""];
    const hops = answer.depth > 1 ? Math.max(0, ...items.map((i) => (i.kind === "site" ? i.hop : 1))) : 0;
    return `${n} ${n === 1 ? w[0] : w[1]}${hops > 1 ? ` · ${hops} hops` : ""}`;
  });

  /** What the answer cannot see, said once under it. */
  const blind = $derived.by(() => {
    if (!answer || answer.status !== "ok") return "";
    const out: string[] = [];
    if (answer.unfollowed && (answer.kind === "sites" || answer.kind === "verdict"))
      out.push(`${answer.unfollowed} dynamic call${answer.unfollowed === 1 ? "" : "s"} in the project cannot be followed`);
    if (answer.partial) out.push(`${answer.partial} file${answer.partial === 1 ? "" : "s"} only partly read`);
    if (answer.skipped) out.push(`${answer.skipped} skipped`);
    return out.join(" · ");
  });

  const codeify = (m: string) => esc(m).replace(/`([^`]+)`/g, "<code>$1</code>");

  /** A call: its line, inside the function making it. */
  function openSite(it: Omit<QSite, "kind">) {
    const related = it.caller ? [{ start: it.caller.line, end: it.caller.end }] : [];
    onopen(it.path, [{ start: it.line, end: it.line }], `${it.module}@${it.line}`, related);
  }

  function open(it: QItem) {
    if (it.kind === "site") {
      openSite(it);
    } else if (it.kind === "module") {
      onopen(it.path, it.how ? [{ start: it.line, end: it.line }] : [], it.module);
    } else if (it.kind === "test") {
      onopen(it.path, [{ start: it.line, end: it.end }], `${it.module} ${it.name}`);
    } else if (it.kind === "cycle") {
      if (it.calls[0]) openSite(it.calls[0]);
    } else {
      onopen(it.path, [{ start: it.line, end: it.end }], fnId(it.module, it.name, it.arity));
    }
  }

  /** Open an item, and copy a name — the next query starts from it. */
  function openCopy(it: QItem, key: string, name: string) {
    open(it);
    void writeText(name)
      .then(() => {
        copied = key;
        clearTimeout(copiedTimer);
        copiedTimer = setTimeout(() => (copied = null), 1400);
      })
      .catch(() => {});
  }

  /** A callback chip: the function, or — missing — the behaviour's `@callback`. */
  function openCallback(m: QModule, c: { name: string; arity: number; line: number | null; declared: number }) {
    if (c.line != null) onopen(m.path, [{ start: c.line, end: c.line }], fnId(m.module, c.name, c.arity));
    else if (answer?.origin?.path) onopen(answer.origin.path, [{ start: c.declared, end: c.declared }], `@callback ${c.name}/${c.arity}`);
  }

  /** A function named by identity, wherever the answer knows it from. */
  function openId(id: string) {
    const o = answer?.origin;
    if (o && o.path && fnId(o.module, o.fun ?? "", o.arity ?? 0) === id && o.line && o.end) {
      return onopen(o.path, [{ start: o.line, end: o.end }], id);
    }
    for (const it of items) {
      if (it.kind !== "site") continue;
      if (it.caller && fnId(it.module, it.caller.name, it.caller.arity) === id)
        return onopen(it.path, [{ start: it.caller.line, end: it.caller.end }], id);
      const t = it.target;
      if (t.path && t.line && t.end && fnId(t.module, t.fun, t.arity) === id) return onopen(t.path, [{ start: t.line, end: t.end }], id);
    }
    if (o?.path && !o.fun) onopen(o.path, [], o.module);
  }

  /**
   * A row clicked: its code opens, and its full name is copied — a list of
   * modules or functions is where the next query starts, so the name is ready to
   * paste into it. Said on the row, briefly, not in a toast.
   */
  let copied = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  function openRow(r: Row) {
    if (r.at != null) open(items[r.at]);
    else if (r.root) openId(`${r.root.module}.${r.root.fun}`);
    void writeText(r.full).then(() => {
      copied = r.key;
      clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => (copied = null), 1400);
    }).catch(() => {});
  }

  // The `?` card closes like any popover: a click outside it, or esc.
  let helpEl = $state<HTMLDivElement | null>(null);
  let helpBtn = $state<HTMLButtonElement | null>(null);
  function onWindowDown(e: MouseEvent) {
    if (!helpOpen) return;
    const t = e.target as Node;
    if (helpEl?.contains(t) || helpBtn?.contains(t)) return;
    helpOpen = false;
  }
  function onWindowKey(e: KeyboardEvent) {
    if (big && e.key === "Escape") {
      e.stopPropagation();
      e.preventDefault();
      big = false;
      return;
    }
    if (helpOpen && e.key === "Escape") {
      e.stopPropagation();
      helpOpen = false;
    }
  }

  // ---- graph: hover traces, a click pins ------------------------------------

  function nodeOf(t: EventTarget | null): HTMLElement | null {
    return (t as Element | null)?.closest?.<HTMLElement>("[data-node]") ?? null;
  }

  function graphClick(e: MouseEvent) {
    if (dragged) return void (dragged = false);
    // A cycle: a function inside a boundary opens its code; an arrow opens the
    // line of its call.
    const t = e.target as Element | null;
    const fnAt = t?.closest?.<SVGElement>("[data-fnat]");
    const cyc = t?.closest?.<SVGElement>("[data-cyc]");
    if (fnAt || cyc) {
      const [i, j, end] = ((fnAt ?? cyc)!.dataset[fnAt ? "fnat" : "cyc"] ?? "").split(":");
      const it = items[Number(i)];
      const call = it?.kind === "cycle" ? it.calls[Number(j)] : null;
      if (call && cyc && !fnAt) openSite(call);
      else if (call && end === "c" && call.caller)
        onopen(call.path, [{ start: call.caller.line, end: call.caller.end }], fnId(call.module, call.caller.name, call.caller.arity));
      else if (call?.target.path && call.target.line && call.target.end)
        onopen(call.target.path, [{ start: call.target.line, end: call.target.end }], fnId(call.target.module, call.target.fun, call.target.arity));
      const n = nodeOf(e.target);
      pin = n && pin !== n.dataset.node ? (n.dataset.node ?? null) : null;
      return;
    }
    const n = nodeOf(e.target);
    if (!n) return void (pin = null);
    const id = n.dataset.node ?? "";
    pin = pin === id ? null : id;
    if (!pin) return;
    if (n.dataset.k != null) open(items[Number(n.dataset.k)]);
    else if (n.dataset.mod && n.dataset.f) {
      // A step or a chain node: the answer knows where it is.
      const st = stepsOf.find((x) => fnId(x.module, x.name, x.arity) === `${n.dataset.mod}.${n.dataset.f}`);
      if (st) open(st);
      else openId(`${n.dataset.mod}.${n.dataset.f}`);
    } else if (n.dataset.mod && groups.length) {
      const g = groups.find((x) => x.module === n.dataset.mod);
      if (g?.sites[0]) open(g.sites[0].site);
      else if (answer?.origin?.path) onopen(answer.origin.path, [], n.dataset.mod);
    }
    // A module node (`used_by()`'s target): its file, when the project has it.
    else if (n.dataset.mod && answer?.origin?.module === n.dataset.mod && answer.origin.path)
      onopen(answer.origin.path, [], n.dataset.mod);
  }

  // ---- graph: zoom ------------------------------------------------------------
  //
  // A graph drawn at its own size (queryGraph's `natural`) opens fitted to its
  // box — all of it at once, never past actual size — and zooms from there; at
  // 100% a wide one scrolls sideways. The
  // scale is applied to the drawn <svg> directly — re-rendering the markup would
  // drop the hover and pin classes painted on it. `null` is "fit", which follows
  // the box as it is resized. The note's graph and the open one zoom apart.
  let zoom = $state<number | null>(null);
  let boxW = $state(0);
  let bigZoom = $state<number | null>(null);
  let bigW = $state(0);
  let bigH = $state(0);
  const zoomable = $derived(svg.includes("max-width:none"));
  const graphSize = $derived.by(() => {
    let w = 0, h = 0;
    for (const m of svg.matchAll(/viewBox="0 0 ([\d.]+) ([\d.]+)"/g)) {
      w = Math.max(w, Number(m[1]));
      h += Number(m[2]);
    }
    return { w, h };
  });
  /** The scale that fits `w × h` in a box — never past actual size. */
  const fitIn = (w: number, h: number, bw: number, bh: number) =>
    bw > 0 && w > 0 ? Math.min(1, (bw - 4) / w, bh > 0 && h > 0 ? (bh - 4) / h : 1) : 1;
  const scaleNow = $derived(zoom ?? fitIn(graphSize.w, 0, boxW, 0));
  // The open graph's box has 12px of padding round the drawing.
  const bigNow = $derived(bigZoom ?? fitIn(graphSize.w, graphSize.h, bigW - 24, bigH - 24));
  const ZMIN = 0.25, ZMAX = 2;
  const clampZ = (z: number) => Math.min(ZMAX, Math.max(ZMIN, Math.round(z * 100) / 100));

  // Zooming holds a point still — the pointer's for ⌘-scroll, the middle of the
  // box for the buttons — or the part you were looking at slides out of view and
  // has to be found again. Plain, not $state: only the sizing below reads it.
  let anchor: { host: HTMLElement; ax: number; ay: number; fx: number; fy: number } | null = null;
  function hold(host: HTMLElement | null, ax?: number, ay?: number) {
    if (!host) return;
    const x = ax ?? host.clientWidth / 2, y = ay ?? host.clientHeight / 2;
    anchor = { host, ax: x, ay: y, fx: (host.scrollLeft + x) / host.scrollWidth, fy: (host.scrollTop + y) / host.scrollHeight };
  }
  function zoomBy(f: number, ax?: number, ay?: number) {
    const next = clampZ(scaleNow * f);
    if (next === scaleNow) return;
    hold(graphEl, ax, ay);
    zoom = next;
  }
  function bigBy(f: number, ax?: number, ay?: number) {
    const next = clampZ(bigNow * f);
    if (next === bigNow) return;
    hold(bigEl, ax, ay);
    bigZoom = next;
  }

  /** Size every natural svg in `host` at `k` — or, at null, fitted to the box. */
  function sizeGraphs(host: HTMLElement | null, k: number | null, bw: number, bh: number) {
    for (const el of host?.querySelectorAll<SVGSVGElement>("svg.reach") ?? []) {
      if (el.style.maxWidth !== "none") continue;
      const vb = el.viewBox.baseVal;
      const s = k ?? fitIn(graphSize.w, bh ? graphSize.h : 0, bw, bh);
      el.style.width = `${vb.width * s}px`;
      el.style.height = `${vb.height * s}px`;
    }
    if (host && anchor?.host === host) {
      host.scrollLeft = anchor.fx * host.scrollWidth - anchor.ax;
      host.scrollTop = anchor.fy * host.scrollHeight - anchor.ay;
      anchor = null;
    }
  }
  // Read zoom / the box / svg; write the drawn svg's size, never state.
  $effect(() => {
    const z = zoom;
    sizeGraphs(graphEl, z, boxW, 0);
  });
  $effect(() => {
    const z = bigZoom;
    sizeGraphs(bigEl, z, bigW - 24, bigH - 24);
  });

  // Pinch, or ⌘-scroll, zooms; a plain scroll still scrolls. Not an `onwheel`
  // attribute: Svelte makes wheel listeners passive, and a passive one cannot
  // stop the page zooming instead.
  function wheelZoom(el: HTMLElement | null, by: (f: number, ax?: number, ay?: number) => void) {
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      if (!zoomable || !(e.ctrlKey || e.metaKey)) return;
      e.preventDefault();
      const r = el.getBoundingClientRect();
      by(Math.exp(-e.deltaY * 0.01), e.clientX - r.left, e.clientY - r.top);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }
  $effect(() => wheelZoom(graphEl, zoomBy));
  $effect(() => wheelZoom(bigEl, bigBy));

  // Drag empty space to move the drawing, as a canvas does — a zoomed-in graph
  // is otherwise moved only by scrollbars. A press on a function or a call label
  // is still a click, and the click that ends a drag is not one (it would unpin).
  // Plain: only the handlers read it.
  let dragged = false;
  function panDrag(el: HTMLElement | null) {
    if (!el) return;
    let id: number | null = null, sx = 0, sy = 0, l = 0, t = 0;
    const down = (e: PointerEvent) => {
      if (e.button !== 0 || (e.target as Element | null)?.closest?.("[data-node], [data-cyc]")) return;
      id = e.pointerId;
      [sx, sy, l, t] = [e.clientX, e.clientY, el.scrollLeft, el.scrollTop];
      dragged = false;
    };
    const move = (e: PointerEvent) => {
      if (e.pointerId !== id) return;
      const dx = e.clientX - sx, dy = e.clientY - sy;
      if (!dragged) {
        if (Math.hypot(dx, dy) < 4) return;
        dragged = true;
        el.setPointerCapture(e.pointerId);
        el.classList.add("panning");
      }
      el.scrollLeft = l - dx;
      el.scrollTop = t - dy;
    };
    const up = (e: PointerEvent) => {
      if (e.pointerId !== id) return;
      id = null;
      el.classList.remove("panning");
    };
    el.addEventListener("pointerdown", down);
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
    return () => {
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
  }
  $effect(() => panDrag(graphEl));
  $effect(() => panDrag(bigEl));

  // ---- graph: open over the window ---------------------------------------------
  //
  // A big answer — a four-hop chain, a flow of sixty steps — does not read in a
  // note's column at any zoom: fitted it is too small, at size it is a window
  // to scroll. *Open* lays it over the window, nearly edge to edge, scrolling
  // both ways, fitted to start. Hover still traces; clicking a function opens
  // its code and comes back to the note, the path left pinned in the note's
  // graph — the code is what the modal would otherwise be covering.
  let big = $state(false);
  let bigEl = $state<HTMLDivElement | null>(null);
  function openBig() {
    bigZoom = null;
    big = true;
  }
  function bigClick(e: MouseEvent) {
    if (dragged) return void (dragged = false);
    const t = e.target as Element | null;
    const hit = !!t?.closest?.("[data-node], [data-cyc]");
    graphClick(e);
    if (hit && (pin || t?.closest?.("[data-cyc], [data-fnat]"))) big = false;
  }
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  // Reads hover / pin / svg; writes classes on the drawn markup, never state.
  // Every path through the node lights — what leads to it and where it goes —
  // and keeps flowing while you read the code it opened.
  $effect(() => {
    const id = hover ?? pin;
    const p = pin;
    svg;
    for (const host of [graphEl, bigEl]) paint(host?.querySelector("svg.reach") ?? null, id, p);
  });
  function paint(el: Element | null, id: string | null, p: string | null) {
    if (!el) return;
    const edges = [...el.querySelectorAll<SVGElement>(".edge")].map((e) => ({ from: e.dataset.from ?? "", to: e.dataset.to ?? "" }));
    // In a loop every path leads everywhere, so a cycle lights only the
    // function's own arrows; elsewhere, every path through it.
    const lit = !id
      ? new Set<string>()
      : el.classList.contains("ring")
        ? new Set(edges.filter((x) => x.from === id || x.to === id).map((x) => `${x.from}→${x.to}`))
        : through(edges, id);
    const on = new Set<string>(id ? [id] : []);
    el.classList.toggle("focusing", !!id);
    for (const e of el.querySelectorAll<SVGElement>(".edge, .head")) {
      const yes = lit.has(`${e.dataset.from}→${e.dataset.to}`);
      e.classList.toggle("lit", yes);
      if (yes) {
        on.add(e.dataset.from ?? "");
        on.add(e.dataset.to ?? "");
      }
    }
    for (const n of el.querySelectorAll<SVGElement>("[data-node]")) {
      n.classList.toggle("lit", !!id && on.has(n.dataset.node ?? ""));
      n.classList.toggle("pinned", !!p && n.dataset.node === p);
    }
  }

  // ---- the ? card ----------------------------------------------------------

  const kindWords = (k: string) =>
    ({ fnref: "a function", modref: "a module", sites: "call sites", modules: "modules", functions: "functions", verdict: "a verdict" })[k] ?? k;
  const takesWord = (t: string) => ({ ref: "a function or module", module: "a module", sites: "call sites" })[t] ?? t;

  const fitsHere = (s: StepDoc) => {
    if (!kindAt || s.source) return false;
    const want = kindAt === "fnref" ? ["ref"] : kindAt === "modref" ? ["ref", "module"] : [kindAt];
    return s.takes.some((t) => want.includes(t));
  };
</script>

<div class="qc" class:dirty class:broken={answer?.kind === "verdict" && answer.holds === false} class:collapsed bind:this={root}>
  <div class="top">
    {#if !collapsed}
      <button class="play" onclick={run} title="Run (⌘↵)" aria-label="Run">
        <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1 0 L10 5 L1 10z" /></svg>
      </button>
    {/if}
    {#if !typing || collapsed}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="compact" title={text} onclick={onCompactClick}>{@html compact}</div>
    {/if}
    <div class="ed" class:gone={!typing || collapsed} bind:this={edEl}>
      <pre aria-hidden="true">{@html painted}</pre>
      <textarea
        bind:this={ta}
        bind:value={text}
        rows="1"
        spellcheck="false"
        readonly={collapsed}
        placeholder="MyApp.Billing.charge/2 |> called_by()"
        oninput={() => void analyze(true)}
        onclick={() => void analyze(true)}
        onkeydown={onKey}
        onfocus={() => (typing = true)}
        onblur={() =>
          setTimeout(() => {
            if (document.activeElement === ta) return;
            menuClose();
            if (text.trim()) typing = false;
          }, 120)}
      ></textarea>
    </div>
    {#if !collapsed}
      <button class="qbtn" bind:this={helpBtn} onclick={() => (helpOpen = !helpOpen)} title="What can I write?">?</button>
      <button class="qbtn x" onclick={onremove} title="Remove this query">×</button>
    {/if}
  </div>

  {#if options.length && !collapsed}
    <div class="menu" style:left="{menuX}px" style:top="{menuY}px" role="listbox">
      {#each options as o, i (i)}
        {#if i === 0 || options[i - 1].head !== o.head}<div class="mh">{o.head}</div>{/if}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="mo" class:on={i === sel} role="option" tabindex="-1" aria-selected={i === sel} onmousedown={(e) => (e.preventDefault(), void accept(i))}>
          <b>{o.label}</b><span>{o.hint}</span>{#if o.ty}<i>{o.ty}</i>{/if}
        </div>
      {/each}
    </div>
  {/if}

  {#if helpOpen && !collapsed}
    <div class="help" bind:this={helpEl}>
      {#if answer?.kind === "steps"}
        <h4>How to read the answer</h4>
        <div class="legend3">
          <span><span class="st visible">✓</span> it records something you can see in production — a metric, a log or a trace</span>
          <span><span class="st quiet">–</span> quiet: it records nothing, but only passes work on inside the app</span>
          <span><span class="st blind">⚠</span> blind spot: it records nothing <i>and</i> calls outside the app — a library, an API, the database</span>
          <span><b>metric</b> a number on a dashboard · <b>log</b> a line in your logs · <b>trace</b> a bar in a trace view</span>
        </div>
      {:else if withCallbacks}
        <h4>How to read the answer</h4>
        <div class="legend3">
          <span><span class="st visible">✓</span> complete: it defines every callback the behaviour asks for</span>
          <span><span class="st blind">⚠</span> n missing: it declares the behaviour but leaves callbacks out — calling one would crash</span>
          <span>Click a callback to open it; a missing one opens the behaviour's <code>@callback</code>.</span>
        </div>
      {:else if answer?.kind === "tests"}
        <h4>How to read the answer</h4>
        <div class="legend3">
          <span>Tests whose body calls it — or a <code>setup</code> or helper in their file does. <b>calls it</b>: directly; <b>via X</b>: through X, with <code>depth:</code>.</span>
          <span>Calls, not coverage: a test can call it and never reach a branch of it.</span>
        </div>
      {/if}
      <p class="intro">
        Start from a <b>module</b> or a <b>function</b> — its full name, or the shortest unique part, as in prose —
        or find one with <code>functions(named: "…")</code> / <code>modules(named: "…")</code>. Then steps, joined by
        <code>|&gt;</code>.
      </p>
      <h4>Steps{kindAt ? ` — lit: what fits ${kindWords(kindAt)}` : ""}</h4>
      {#each steps.filter((s) => !s.source) as s (s.name)}
        <div class="r" class:on={fitsHere(s)}>
          <div class="l1">
            <b>{s.name}({s.arg && !s.optional ? s.arg : ""})</b>
            <span class="on">on {s.takes.map(takesWord).join(", ")}</span>
            <span class="gives">→ {s.gives}</span>
          </div>
          <div class="d">{s.doc}</div>
          <code>{s.ex}</code>
        </div>
      {/each}
      <div class="tip">
        <kbd>⌘R</kbd> or <kbd>⌘↵</kbd> runs · <kbd>esc</kbd> closes ·
        <button class="link" onclick={() => ((helpOpen = false), (guideOpen = true))}>The Gloom-lang guide →</button>
      </div>
    </div>
  {/if}

  {#if !collapsed && ran.trim()}
    <div class="out">
      <div class="strip">
        {#if !model.generation}
          <span class="stale">reading the project…</span>
        {:else if answer?.status === "ok"}
          <span class="count">{count}</span>
        {/if}
        <span class="sp"></span>
        {#if model.generation}
          {#if dirty}<span class="stale">edited — ▶ to run</span>{:else}<span class="live">● live</span>{/if}
        {/if}
        {#if many}
          <div class="seg">
            <button class:on={shape === "list"} onclick={() => setShape("list")}>List</button>
            <button class:on={shape === "graph"} disabled={!graphable} title={graphable ? "" : "A graph needs one module or function to draw around"} onclick={() => setShape("graph")}>Graph</button>
          </div>
        {/if}
        {#if shape === "graph" && zoomable}
          <div class="seg zoom">
            <button onclick={() => zoomBy(1 / 1.25)} disabled={scaleNow <= ZMIN} title="Zoom out — or pinch, or ⌘-scroll">−</button>
            <button class="pct" onclick={() => (zoom = 1)} title="Actual size">{Math.round(scaleNow * 100)}%</button>
            <button onclick={() => zoomBy(1.25)} disabled={scaleNow >= ZMAX} title="Zoom in — or pinch, or ⌘-scroll">+</button>
            <button class:on={zoom === null} onclick={() => (zoom = null)} title="Fit the whole graph to the pane">Fit</button>
          </div>
        {/if}
        {#if shape === "graph" && svg}
          <button class="openbig" onclick={openBig} title="Open the whole graph over the window">⤢ Open</button>
        {/if}
      </div>
      <div class="res" class:whole={!!svg}>
        {#if !model.generation}
          <div class="wait">The answer comes from every file, so it waits for all of them.</div>
        {:else if answer?.status === "error" && answer.error}
          <div class="err">{@html codeify(answer.error.message)}</div>
        {:else if answer?.kind === "fnref" || answer?.kind === "modref"}
          <div class="wait">{answer.origin?.module}{answer.origin?.fun ? `.${answer.origin.fun}` : ""} — add a step with <code>|&gt;</code>.</div>
        {:else if answer?.kind === "verdict"}
          <div class="claim" class:ok={answer.holds}>
            <span class="badge">{answer.holds ? "✓ Holds" : "✗ Broken"}</span>
            <span class="s">{answer.holds ? "Nothing found — checked against the whole project, just now." : `${items.length} ${items.length === 1 ? "place breaks" : "places break"} it:`}</span>
          </div>
          {#each rows as r (r.key)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="row" class:new={fresh.has(r.key)} onclick={() => openRow(r)}>
              <span class="nm" title="{r.full} — click to open and copy">{r.name}</span><span class="wh" title={r.whereFull}>{r.where}</span>
              {#if copied === r.key}<span class="tag done">copied</span>{/if}
            </div>
          {/each}
        {:else if answer && !items.length}
          <div class="wait">
            {answer.kind === "cycles"
              ? "No cycles — no module here calls back into one that calls it."
              : answer.kind === "tests"
                ? "No test calls it."
                : answer.shape === "untested"
                  ? "Every public function here is called by a test."
                  : "Nothing."}
          </div>
        {:else if svg}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div
            class="graph"
            bind:this={graphEl}
            bind:clientWidth={boxW}
            onclick={graphClick}
            onmouseover={(e) => (hover = nodeOf(e.target)?.dataset.node ?? null)}
            onmouseleave={() => (hover = null)}
            onfocus={() => {}}
          >{@html svg}</div>
        {:else if byModule}
          <!-- A module in: the modules on the other end, each opening into its calls. -->
          {#each groups as g (g.module)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="row" onclick={() => toggleGroup(g.module)}>
              <span class="chev">{openGroups.has(g.module) ? "▾" : "▸"}</span>
              <span class="nm" title={g.module}>{g.label}</span>
              <span class="wh">{g.rel ?? (g.ink === "app" ? "" : g.ink === "lib" ? "library" : "stdlib")}</span>
              <span class="cnt">{g.sites.length} call{g.sites.length === 1 ? "" : "s"}</span>
            </div>
            {#if openGroups.has(g.module)}
              {#each g.sites as { site, at } (at)}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div class="row sub" onclick={() => open(site)}>
                  <span class="nm">{site.caller ? `${short(site.module)}.${site.caller.name}/${site.caller.arity}` : site.at ? `${short(site.module)} · ${site.at}` : short(site.module)} → {short(site.target.module)}{site.target.fun ? `.${targetFn(site.target)}` : ""}</span>
                  <span class="wh" title="{site.rel}:{site.line}">{fileOf(site.rel)}:{site.line}</span>
                </div>
              {/each}
            {/if}
          {/each}
        {:else if answer?.kind === "tests"}
          {#each testFiles as f (f.rel)}
            <div class="grp" title={f.rel}>{fileOf(f.rel)}</div>
            {#each [...f.describes] as [d, list] (d)}
              {#if d}<div class="row desc"><span class="kw">describe</span><span class="tw">"{d}"</span></div>{/if}
              {#each list as { t, at } (at)}
                {@const key = `${t.rel}:${t.line}`}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div class="row" class:indent={!!d} class:new={fresh.has(key)} onclick={() => openCopy(t, key, t.name)}>
                  <span class="tw" title="{t.module} — {t.name}">"{t.name}"</span>
                  <span class="wh" title="{t.rel}:{t.line}">{fileOf(t.rel)}:{t.line}</span>
                  {#if copied === key}<span class="tag done">copied</span>{:else if t.via}<span class="tag" title={t.via}>via {short(t.via.slice(0, t.via.lastIndexOf(".", t.via.indexOf("/"))))}{t.via.slice(t.via.lastIndexOf(".", t.via.indexOf("/")))}</span>{:else}<span class="tag ok">calls it</span>{/if}
                </div>
              {/each}
            {/each}
          {/each}
        {:else if answer?.kind === "cycles"}
          <!-- The loop, then each link with every call that makes it — a link is
               cut by removing all of its calls, so the count is the finding. -->
          {#each items as it, i (i)}
            {#if it.kind === "cycle"}
              <div class="row cyc"><span class="nm" title={[...it.modules, it.modules[0]].join(" → ")}>⟳ {[...it.modules, it.modules[0]].map(short).join(" → ")}</span></div>
              {#each cycleLinks(it) as l (l.from)}
                <div class="row link">
                  <span class="nm" title="{l.from} → {l.to}">{short(l.from)} <span class="ar">calls</span> {short(l.to)}</span>
                  <span class="cnt">{l.calls.length} call{l.calls.length === 1 ? "" : "s"}</span>
                </div>
                {#each l.calls as { site: c, at } (at)}
                  {@const key = `${i}:${at}`}
                  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                  <div class="row sub" title="{c.module} · {callerOf(c)} → {c.target.module}{c.target.fun ? `.${targetFn(c.target)}` : ""} — click to open the call" onclick={() => openSite(c)}>
                    <span class="nm">{callerOf(c)} <span class="ar">→</span> {short(c.target.module)}{c.target.fun ? `.${targetFn(c.target)}` : ""}</span>
                    <span class="wh" title="{c.rel}:{c.line}">{fileOf(c.rel)}:{c.line}</span>
                  </div>
                {/each}
              {/each}
            {/if}
          {/each}
        {:else if answer?.kind === "steps"}
          <!-- A flow's footprint as the tree the code calls it in: one line a
               step, its verdict first, indented under the step that calls it. -->
          {#if stepPath.size && stepPath.size < stepsOf.length}
            <div class="smore">
              {#if allSteps}
                All {stepsOf.length} steps.
                <button onclick={() => (allSteps = false)}>Only what records, and the way to it</button>
              {:else}
                What records or is blind, and the way to it — {stepsOf.length - shownSteps.length} quiet steps hidden.
                <button onclick={() => (allSteps = true)}>Show all {stepsOf.length}</button>
              {/if}
            </div>
          {/if}
          {#each shownSteps as st (fnId(st.module, st.name, st.arity))}
            {@const sig = st.signals[0]}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="sline {st.verdict}" title={stepWhy(st)} onclick={() => open(st)}>
              <span class="st {st.verdict}">{st.verdict === "visible" ? "✓" : st.verdict === "blind" ? "⚠" : "–"}</span>
              <span class="sf" style="padding-left:{(st.hop - 1) * 16}px">{#if st.hop > 1}<span class="br">└</span>{/if}{#if !sameModule(st)}<span class="sm">{short(st.module)}.</span>{/if}{st.name}/{st.arity}</span>
              {#if st.verdict === "visible"}
                <span class="cbs">{#each kindsOf(st) as [k, n] (k)}<span class="cb s-{k}{k === 'log' && st.signals.some((x) => x.kind === 'log' && x.level === 'error') ? ' s-err' : ''}">{k === "log" && n === 1 ? sigWord(k, sig.kind === "log" ? sig.level : st.signals.find((x) => x.kind === "log")?.level ?? null) : k}{n > 1 ? ` ×${n}` : ""}</span>{/each}</span>
                <span class="sv">{sig.text}</span>
              {:else if st.verdict === "blind"}
                <span class="cb s-blind">blind</span><span class="sv">calls {st.outside.map((o) => o.split(".").slice(-2).join(".")).join(", ")}</span>
              {:else}
                <span class="cb s-quiet">quiet</span><span class="sv"></span>
              {/if}
              <span class="sl">{fileOf(st.rel)}:{st.line}</span>
            </div>
          {/each}
        {:else if withCallbacks}
          <!-- Implementers, one line each: complete, or what is missing. -->
          {#each items as it, i (i)}
            {#if it.kind === "module"}
              {@const missing = it.callbacks?.filter((c) => c.line == null).length ?? 0}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="sline imp {missing ? 'blind' : ''}" title="{it.module} — {it.how} at {it.rel}:{it.line}" onclick={() => openCopy(it, it.module, it.module)}>
                <span class="st {missing ? 'blind' : 'visible'}">{missing ? "⚠" : "✓"}</span>
                <span class="sf">{short(it.module)}</span>
                <span class="cb {missing ? 's-blind' : 's-ok'}">{missing ? `${missing} missing` : "complete"}</span>
                <span class="sv">
                  {#each it.callbacks ?? [] as c (c.name + c.arity)}
                    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                    <span class="cbk" class:no={c.line == null} onclick={(e) => (e.stopPropagation(), openCallback(it, c))}>{c.line == null ? "✗" : "✓"} {c.name}/{c.arity}</span>
                  {/each}
                </span>
                <span class="sl">{copied === it.module ? "copied" : `${fileOf(it.rel)}:${it.line}`}</span>
              </div>
            {/if}
          {/each}
        {:else if answer?.shape === "ranked"}
          <table class="rank">
            <thead><tr><th>#</th><th>function</th><th class="r">lines</th><th class="r">clauses</th><th>where</th></tr></thead>
            <tbody>
              {#each items as it, i (i)}
                {#if it.kind === "fn"}
                  {@const key = fnId(it.module, it.name, it.arity)}
                  <tr class:new={fresh.has(key)} title="{key} — click to open and copy" onclick={() => openCopy(it, key, key)}>
                    <td class="i">{i + 1}</td>
                    <td class="f">{#if !answer.origin || answer.origin.module !== it.module}<span class="mod">{short(it.module)}.</span>{/if}{it.name}/{it.arity}</td>
                    <td class="r n">{it.size}</td>
                    <td class="r c">{it.clauses > 1 ? it.clauses : ""}</td>
                    <td class="w">{copied === key ? "copied" : `${fileOf(it.rel)}:${it.line}`}</td>
                  </tr>
                {/if}
              {/each}
            </tbody>
          </table>
        {:else if surface}
          <div class="surface">
            {#each [["public", surface.public], ["private", surface.private]] as const as [k, list] (k)}
              <div class="col {k}">
                <div class="clabel"><span class="bar"></span>{k}<span class="n">{list.length}</span></div>
                {#if list.length}
                  <table>
                    <tbody>
                      {#each list as f (f.r.key)}
                        <tr class:new={fresh.has(f.r.key)} title="{f.r.full} — click to open and copy" onclick={() => openRow(f.r)}>
                          <td>{f.name}<span class="ar">{f.arity}</span></td>
                          <td class="ln">{copied === f.r.key ? "copied" : f.line}</td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                {:else}
                  <p class="none">nothing {k} here</p>
                {/if}
              </div>
            {/each}
          </div>
        {:else}
          {#if answer?.shape === "untested" && answer.total != null}
            <div class="summary"><b>{items.length} of {answer.total}</b> public functions are not called by any test.</div>
          {/if}
          {#each rows as r (r.key)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="row" class:tree={!!r.branch || !!r.root} class:root={!!r.root} class:new={fresh.has(r.key)} onclick={() => openRow(r)}>
              {#if r.branch}<span class="br">{r.branch}</span>{/if}
              <span class="nm" title="{r.full} — click to open and copy">{r.name}</span><span class="wh" title={r.whereFull}>{r.where}</span>
              {#if copied === r.key}<span class="tag done">copied</span>{:else if r.tag}<span class="tag">{r.tag}</span>{/if}
            </div>
          {/each}
        {/if}
        {#if blind}<div class="blind">{blind}</div>{/if}
      </div>
    </div>
  {/if}
</div>

<svelte:window onmousedown={onWindowDown} onkeydown={onWindowKey} />

{#if big && svg}
  <div class="bigq" use:portal role="dialog" aria-label="The whole graph">
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scrim" onclick={() => (big = false)}></div>
    <div class="panel">
      <header>
        <code class="q" title={ran}>{ran}</code>
        {#if count}<span class="n">{count}</span>{/if}
        <span class="hint">hover traces a path · click a function to open its code</span>
        <span class="sp"></span>
        {#if zoomable}
          <div class="seg zoom">
            <button onclick={() => bigBy(1 / 1.25)} disabled={bigNow <= ZMIN} title="Zoom out — or pinch, or ⌘-scroll">−</button>
            <button class="pct" onclick={() => (bigZoom = 1)} title="Actual size">{Math.round(bigNow * 100)}%</button>
            <button onclick={() => bigBy(1.25)} disabled={bigNow >= ZMAX} title="Zoom in — or pinch, or ⌘-scroll">+</button>
            <button class:on={bigZoom === null} onclick={() => (bigZoom = null)} title="Fit the whole graph to the window">Fit</button>
          </div>
        {/if}
        <button class="done" onclick={() => (big = false)} title="Back to the note (esc)">Done <kbd>esc</kbd></button>
      </header>
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="graph big"
        bind:this={bigEl}
        bind:clientWidth={bigW}
        bind:clientHeight={bigH}
        onclick={bigClick}
        onmouseover={(e) => (hover = nodeOf(e.target)?.dataset.node ?? null)}
        onmouseleave={() => (hover = null)}
        onfocus={() => {}}
      >{@html svg}</div>
    </div>
  </div>
{/if}

{#if guideOpen}
  <GloomLangGuide onclose={() => (guideOpen = false)} />
{/if}

<style>
  .qc {
    position: relative;
    margin: 6px 0 14px;
    border: 1px solid var(--doc-line);
    border-radius: 10px;
    background: var(--bg);
    color: var(--fg);
    font-family: var(--sans);
  }
  :global(.dark) .qc {
    background: var(--bg-raised);
  }
  .qc:focus-within {
    border-color: color-mix(in srgb, var(--ask) 50%, var(--doc-line));
  }
  .qc.broken {
    border-color: color-mix(in srgb, var(--priv) 55%, var(--doc-line));
  }
  .qc.collapsed {
    background: transparent;
  }
  .top {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px;
  }
  .collapsed .top {
    padding: 4px 10px;
  }
  .play {
    flex: none;
    width: 26px;
    height: 26px;
    margin-top: 1px;
    border: 0;
    border-radius: 50%;
    background: var(--ask);
    color: var(--bg);
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .play svg {
    width: 10px;
    height: 10px;
    margin-left: 2px;
    fill: currentColor;
  }
  .dirty .play {
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--ask) 25%, transparent);
  }
  /* Not being typed in: one line, short names, the full query in the tooltip. */
  .compact {
    flex: 1;
    min-width: 0;
    padding: 3px 6px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font: 13px/22px var(--mono);
    cursor: text;
    border-radius: 6px;
  }
  .compact:hover {
    background: var(--bg-inset);
  }
  .collapsed .compact {
    font-size: 12px;
    line-height: 20px;
    cursor: default;
  }
  .collapsed .compact:hover {
    background: none;
  }
  .compact :global(.t-pipe) {
    color: var(--fg-faint);
  }
  .compact :global(.t-step) {
    color: var(--ask);
    font-weight: 600;
  }
  .compact :global(.t-str) {
    color: var(--syn-str);
  }
  .compact :global(.t-ref) {
    color: var(--accent);
  }
  /* The name the query starts from is a badge, and a way to its code. */
  .compact :global(.go) {
    padding: 0 4px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 22%, transparent);
    cursor: pointer;
  }
  .compact :global(.go:hover) {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .collapsed .compact :global(.go) {
    cursor: pointer;
  }
  .compact :global(.bad) {
    color: var(--priv);
    text-decoration: wavy underline var(--priv) 1px;
    text-underline-offset: 3px;
  }
  .ed.gone {
    display: none;
  }
  .ed {
    position: relative;
    flex: 1;
    min-width: 0;
    font: 13px/22px var(--mono);
  }
  .collapsed .ed {
    font-size: 12px;
    line-height: 20px;
  }
  .ed pre,
  .ed textarea {
    margin: 0;
    padding: 3px 6px;
    font: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    border: 0;
    letter-spacing: 0;
    tab-size: 2;
  }
  .ed pre {
    position: absolute;
    inset: 0;
    pointer-events: none;
    color: var(--fg);
  }
  .ed textarea {
    position: relative;
    display: block;
    width: 100%;
    resize: none;
    overflow: hidden;
    background: transparent;
    color: transparent;
    caret-color: var(--fg);
    outline: none;
  }
  .ed textarea::placeholder {
    color: var(--fg-faint);
  }
  .ed :global(.t-pipe) {
    color: var(--fg-faint);
  }
  .ed :global(.t-step) {
    color: var(--ask);
    font-weight: 600;
  }
  .ed :global(.t-str) {
    color: var(--syn-str);
  }
  .ed :global(.t-ref) {
    border-radius: 4px;
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 22%, transparent);
  }
  .ed :global(.bad) {
    color: var(--priv);
    background: color-mix(in srgb, var(--priv) 9%, transparent);
    box-shadow: none;
    text-decoration: wavy underline var(--priv) 1px;
    text-underline-offset: 3px;
  }
  .qbtn {
    flex: none;
    width: 24px;
    height: 24px;
    margin-top: 2px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-faint);
    cursor: pointer;
    font-size: 12px;
  }
  .qbtn:hover {
    border-color: var(--line);
    color: var(--fg);
  }
  .qbtn.x {
    opacity: 0;
  }
  .qc:hover .qbtn.x,
  .qbtn.x:focus-visible {
    opacity: 1;
  }

  .menu {
    position: absolute;
    z-index: 20;
    min-width: 300px;
    max-width: 440px;
    max-height: 250px;
    overflow: auto;
    padding: 4px 0;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgba(10, 12, 16, 0.18);
  }
  .mh,
  .help h4 {
    padding: 4px 12px 2px;
    margin: 0;
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--fg-faint);
  }
  .mo {
    display: flex;
    gap: 10px;
    align-items: baseline;
    padding: 4px 12px;
    cursor: pointer;
    font-size: 12px;
  }
  .mo.on {
    background: color-mix(in srgb, var(--ask) 13%, transparent);
  }
  .mo b {
    font: 500 12px var(--mono);
    white-space: nowrap;
  }
  .mo span {
    color: var(--fg-faint);
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mo i {
    margin-left: auto;
    flex: none;
    font: normal 10.5px var(--mono);
    color: var(--ask);
  }

  /* The card: one column of rows, each wrapping in itself — a two-column grid
     broke the moment a step's example was longer than its column. */
  .help {
    position: absolute;
    right: 8px;
    top: 40px;
    z-index: 15;
    width: min(460px, calc(100% - 16px));
    max-height: 60vh;
    overflow: auto;
    padding: 8px 0;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 10px;
    box-shadow: 0 14px 40px rgba(10, 12, 16, 0.2);
    font-size: 12px;
    line-height: 1.5;
  }
  .help .intro {
    margin: 2px 14px 8px;
    color: var(--fg-dim);
  }
  .help .intro code,
  .help .r code {
    font: 11px var(--mono);
    overflow-wrap: anywhere;
  }
  .help .intro code {
    padding: 0 3px;
    border-radius: 3px;
    background: var(--bg-inset);
  }
  .help h4 {
    margin-top: 4px;
  }
  .help .r {
    padding: 6px 14px;
    border-top: 1px solid var(--line-soft);
  }
  .help .r.on {
    background: color-mix(in srgb, var(--ask) 10%, transparent);
  }
  .help .l1 {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 10px;
  }
  .help .l1 b {
    font: 600 12px var(--mono);
    color: var(--ask);
  }
  .help .l1 .on {
    flex: 1;
    min-width: 0;
    font-size: 11px;
    color: var(--fg-faint);
  }
  .help .l1 .gives {
    font: 10.5px var(--mono);
    color: var(--fg-dim);
  }
  .help .d {
    color: var(--fg-dim);
  }
  .help .r code {
    display: block;
    color: var(--fg-faint);
  }
  .tip {
    margin: 8px 14px 0;
    color: var(--fg-faint);
    font-size: 11px;
  }
  .link {
    border: 0;
    padding: 0;
    background: none;
    color: var(--ask);
    cursor: pointer;
    font: inherit;
  }
  kbd {
    font: 10px var(--mono);
    border: 1px solid var(--line);
    border-bottom-width: 2px;
    border-radius: 4px;
    padding: 0 4px;
  }

  .strip {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-top: 1px solid var(--line-soft);
    background: var(--bg-raised);
    font-size: 11px;
  }
  .dirty .strip,
  .dirty .res {
    opacity: 0.45;
  }
  .count {
    color: var(--fg-dim);
    font-variant-numeric: tabular-nums;
  }
  .sp {
    flex: 1;
  }
  .live {
    color: var(--gloom-deep);
    margin-right: 6px;
  }
  .stale {
    color: var(--fg-dim);
    margin-right: 6px;
  }
  .seg {
    display: flex;
    flex: none;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
  }
  .seg button {
    padding: 2px 8px;
    border: 0;
    background: transparent;
    color: var(--fg-dim);
    font-size: 10.5px;
    cursor: pointer;
  }
  .seg button + button {
    border-left: 1px solid var(--line);
  }
  .seg button.on {
    background: var(--bg-inset);
    color: var(--fg);
    font-weight: 600;
  }
  .seg button:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .zoom .pct {
    min-width: 44px;
    font-variant-numeric: tabular-nums;
  }
  .res {
    max-height: 340px;
    overflow: auto;
    padding: 2px 0 4px;
    border-top: 1px solid var(--line-soft);
  }
  /* A graph is not scrolled inside its box: it is fitted to the pane, whole. */
  .res.whole {
    max-height: none;
    overflow: visible;
  }
  .err {
    padding: 9px 12px;
    font-size: 12px;
    color: var(--priv);
  }
  .wait,
  .blind {
    padding: 9px 12px;
    font-size: 12px;
    color: var(--fg-faint);
    font-style: italic;
  }
  .blind {
    padding-top: 4px;
    font-size: 11px;
  }
  .err :global(code),
  .wait code {
    font: 11.5px var(--mono);
  }
  .row {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 4px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  .row:hover {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }
  .row .nm {
    font-family: var(--mono);
  }
  .row .wh {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 11px var(--mono);
    color: var(--fg-dim);
  }
  /* The Woop's surface, ported (ExploreSections) — the same frame, columns and
     cells, so a module's functions look the same wherever they are asked for. */
  .surface {
    display: grid;
    grid-template-columns: 1fr 1fr;
    margin: 6px 10px 4px;
    border: 1px solid var(--doc-line);
    border-radius: 8px;
    background: var(--code-bg);
    overflow: hidden;
  }
  .surface .col {
    min-width: 0;
  }
  .surface .col + .col {
    border-left: 1px solid var(--line-soft);
  }
  .clabel {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 10px;
    font-size: 9px;
    font-weight: 600;
    letter-spacing: 0.09em;
    text-transform: uppercase;
    color: var(--fg-faint);
    background: var(--doc-raised);
    border-bottom: 1px solid var(--line-soft);
  }
  .clabel .bar {
    width: 12px;
    height: 2px;
    border-radius: 1px;
    background: var(--pub);
  }
  .col.private .clabel .bar {
    background: var(--priv);
  }
  .clabel .n {
    margin-left: auto;
    padding: 0 5px;
    border-radius: 3px;
    font: 400 9px var(--mono);
    background: var(--code-bg);
    color: var(--fg-dim);
  }
  .surface table {
    width: 100%;
    border-collapse: collapse;
  }
  .surface tr {
    cursor: pointer;
  }
  .surface tr:hover {
    background: var(--sel);
  }
  .surface tr:hover td {
    color: var(--accent);
  }
  .surface td {
    height: 23px;
    padding: 0 10px;
    font: 11px var(--mono);
    color: var(--fg-dim);
    border-bottom: 1px solid var(--line-soft);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .surface tr:last-child td {
    border-bottom: 0;
  }
  .surface td .ar {
    color: var(--fg-faint);
  }
  .surface td.ln {
    width: 1%;
    text-align: right;
    font-size: 9.5px;
    color: var(--fg-faint);
    font-variant-numeric: tabular-nums;
  }
  .surface tr.new td {
    animation: newrow 1.6s var(--ease-out);
  }
  .surface .none {
    margin: 0;
    padding: 8px 10px;
    font-size: 11px;
    font-style: italic;
    color: var(--fg-faint);
  }
  .grp {
    padding: 6px 12px 2px;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-faint);
  }
  .grp span {
    font-weight: 400;
  }
  .row .tag.done {
    color: var(--pub);
  }
  .row .tag {
    flex: none;
    font: 10.5px var(--mono);
    color: var(--ask);
  }
  .row.tree {
    gap: 0;
    padding-top: 1px;
    padding-bottom: 1px;
  }
  .row.tree .nm {
    margin-right: 12px;
  }
  .row.root {
    padding-top: 5px;
  }
  .row.root .nm {
    font-weight: 600;
  }
  .br {
    flex: none;
    font: 12px var(--mono);
    white-space: pre;
    color: var(--fg-faint);
  }
  /* ---- stage one's answers (mockup/ask-stage1.html) ---- */
  .row .chev {
    width: 10px;
    flex: none;
    font-size: 9px;
    color: var(--fg-faint);
  }
  .row .cnt {
    font: 11px var(--mono);
    color: var(--fg-dim);
    font-variant-numeric: tabular-nums;
  }
  .row.sub {
    padding-left: 30px;
    font-size: 11.5px;
  }
  /* A cycle's link: which module calls which, and how many calls make it. */
  .row.link {
    padding: 6px 12px 2px 20px;
    cursor: default;
  }
  .row.link:hover {
    background: none;
  }
  .row.link .nm {
    font-weight: 600;
  }
  .row .ar {
    color: var(--fg-faint);
    font-weight: 400;
  }
  /* The flow's tree: indented under its caller, the module said where it changes. */
  .sf .br {
    margin-right: 6px;
    color: var(--fg-faint);
  }
  .sf .sm {
    color: var(--fg-faint);
  }
  .cbs {
    display: flex;
    gap: 4px;
  }
  .smore {
    padding: 6px 12px;
    border-bottom: 1px solid var(--line-soft);
    font-size: 11.5px;
    color: var(--fg-dim);
  }
  .smore button {
    margin-left: 6px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .smore button:hover {
    text-decoration: underline;
  }
  .row.sub .nm {
    color: var(--fg-dim);
  }
  .row.desc .kw {
    font: 11px var(--mono);
    color: var(--fg-faint);
  }
  .row.indent {
    padding-left: 26px;
  }
  .tw {
    font-family: var(--serif);
    font-size: 13px;
  }
  .row .tag.ok {
    color: var(--pub);
  }
  .row .tag.warn {
    color: var(--priv);
  }
  .row.cyc .nm {
    color: var(--priv);
    font-weight: 600;
  }
  .summary {
    padding: 8px 12px 4px;
    font-size: 12.5px;
    color: var(--fg-dim);
  }
  .summary b {
    color: var(--fg);
  }
  .sline {
    display: grid;
    grid-template-columns: 20px minmax(0, auto) auto minmax(0, 1fr) auto;
    gap: 8px;
    align-items: center;
    padding: 5px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  .sline.imp {
    grid-template-columns: 20px minmax(0, auto) auto minmax(0, 1fr) auto;
  }
  .sline + .sline {
    border-top: 1px solid var(--line-soft);
  }
  .sline:hover {
    background: var(--sel);
  }
  .sline.blind {
    background: color-mix(in srgb, var(--priv) 6%, transparent);
  }
  .st {
    display: inline-block;
    width: 20px;
    padding: 1px 0;
    border-radius: 5px;
    text-align: center;
    font: 600 11px var(--sans);
  }
  .st.visible {
    color: var(--pub);
    background: color-mix(in srgb, var(--pub) 13%, transparent);
  }
  .st.quiet {
    color: var(--fg-dim);
    background: var(--bg-inset);
  }
  .st.blind {
    color: #fff;
    background: var(--priv);
  }
  .sf {
    font: 12.5px var(--mono);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sline.quiet .sf {
    color: var(--fg-faint);
  }
  .sline.blind .sf {
    color: var(--priv);
  }
  .cb {
    padding: 1px 7px;
    border-radius: 999px;
    white-space: nowrap;
    font: 600 10px var(--sans);
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .cb.s-trace {
    color: var(--gloom-deep);
    background: color-mix(in srgb, var(--gloom-deep) 12%, transparent);
  }
  .cb.s-log {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }
  .cb.s-log.s-err {
    color: var(--priv);
    background: color-mix(in srgb, var(--priv) 12%, transparent);
  }
  .cb.s-metric {
    color: var(--read);
    background: color-mix(in srgb, var(--read) 13%, transparent);
  }
  .cb.s-quiet {
    color: var(--fg-faint);
    background: var(--bg-inset);
  }
  .cb.s-blind {
    color: #fff;
    background: var(--priv);
  }
  .cb.s-ok {
    color: var(--pub);
    background: color-mix(in srgb, var(--pub) 12%, transparent);
  }
  .sv {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font: 11.5px var(--mono);
    color: var(--fg-dim);
  }
  .sl {
    white-space: nowrap;
    font: 10.5px var(--mono);
    color: var(--fg-faint);
  }
  .cbk {
    margin-right: 10px;
    color: var(--pub);
    cursor: pointer;
  }
  .cbk.no {
    color: var(--priv);
    font-weight: 600;
  }
  .cbk:hover {
    text-decoration: underline;
  }
  table.rank {
    width: calc(100% - 24px);
    margin: 6px 12px;
    border-collapse: collapse;
    font-size: 12px;
  }
  .rank th {
    padding: 4px 8px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.07em;
    text-transform: uppercase;
    color: var(--fg-faint);
  }
  .rank td {
    padding: 5px 8px;
    border-bottom: 1px solid var(--line-soft);
  }
  .rank tr {
    cursor: pointer;
  }
  .rank tbody tr:hover td {
    background: var(--sel);
  }
  .rank .r {
    text-align: right;
  }
  .rank .i {
    width: 1%;
    font: 11px var(--mono);
    color: var(--fg-faint);
  }
  .rank .f {
    font: 12px var(--mono);
  }
  .rank .f .mod {
    color: var(--fg-faint);
  }
  .rank .n {
    font: 600 12px var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .rank .c,
  .rank .w {
    font: 11px var(--mono);
    color: var(--fg-faint);
  }
  .rank tr.new td {
    animation: newrow 1.6s var(--ease-out);
  }
  .help .legend3 {
    display: grid;
    gap: 5px;
    padding: 2px 14px 8px;
    color: var(--fg-dim);
    line-height: 1.5;
  }
  .help .legend3 code {
    font: 11px var(--mono);
  }
  /* graphs of the new answers */
  .graph :global(.fn-mark) {
    font: 600 10px var(--sans);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    fill: var(--pub);
  }
  .graph :global(.fn-mark.quiet) {
    fill: var(--fg-faint);
  }
  .graph :global(.fn-mark.blind) {
    fill: var(--priv);
  }
  .graph :global(.fn.quiet .fn-name) {
    fill: var(--fg-faint);
  }
  .graph :global(.fn.blind .fn-hit) {
    opacity: 1;
    fill: color-mix(in srgb, var(--priv) 10%, transparent);
  }
  .graph :global(.fn.blind .fn-name) {
    fill: var(--priv);
  }
  .graph :global(.edge.cyc) {
    stroke: var(--priv);
    opacity: 0.9;
  }
  .graph :global(.head-cyc) {
    fill: var(--priv);
  }
  /* The link closing the loop — the calls coming back — in its own colour, so
     "both ways" is seen, not inferred from the arrowheads. */
  .graph :global(.edge.cyc.back) {
    stroke: var(--mark);
  }
  .graph :global(.head-cyc.back) {
    fill: var(--mark);
  }
  .graph :global(.edge-label) {
    font: 10px var(--mono);
    fill: var(--fg-faint);
  }

  /* A result the last code change brought in: one wash, then nothing. */
  .row.new {
    animation: newrow 1.6s var(--ease-out);
  }
  @keyframes newrow {
    0%,
    30% {
      background: color-mix(in srgb, var(--ask) 22%, transparent);
    }
    100% {
      background: transparent;
    }
  }
  .claim {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    font-size: 12.5px;
  }
  .claim .badge {
    padding: 2px 8px;
    border-radius: 5px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--priv);
    background: color-mix(in srgb, var(--priv) 15%, transparent);
  }
  .claim.ok .badge {
    color: var(--pub);
    background: color-mix(in srgb, var(--pub) 13%, transparent);
  }
  .claim .s {
    color: var(--fg-dim);
  }

  /* Drawn at its own size (queryGraph's `natural`): a wide one scrolls sideways
     here rather than shrinking its names. */
  /* `width: 0; min-width: 100%` keeps the drawing out of the box's min-content
     width. Without it a 1400px graph widened every flex ancestor up to the
     pane, which pushed the right pane past the window rather than scrolling in
     place. */
  .graph {
    width: 0;
    min-width: 100%;
    overflow-x: auto;
  }
  .openbig {
    flex: none;
    padding: 2px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg-dim);
    font-size: 10.5px;
    cursor: pointer;
  }
  .openbig:hover {
    color: var(--fg);
    border-color: var(--fg-faint);
  }

  /* The whole graph over the window: nearly edge to edge, because the point is
     room — the diagram workspace is smaller since it is built in, not read. On
     <body> (a portal), so nothing in the note clips or transforms it. */
  .bigq {
    position: fixed;
    inset: 0;
    z-index: 70;
    display: grid;
    place-items: center;
    padding: 20px;
    font-family: var(--sans);
    color: var(--fg);
  }
  .bigq .scrim {
    position: absolute;
    inset: 0;
    background: rgba(10, 14, 18, 0.46);
  }
  .bigq .panel {
    position: relative;
    width: 94vw;
    height: 90vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-radius: 12px;
    background: var(--bg);
    box-shadow: 0 30px 80px rgba(10, 12, 16, 0.4);
  }
  .bigq header {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 14px;
    border-bottom: 1px solid var(--line-soft);
    background: var(--bg-raised);
    font-size: 11.5px;
  }
  .bigq .q {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font: 12.5px var(--mono);
    color: var(--fg);
  }
  .bigq .n {
    flex: none;
    color: var(--fg-dim);
    font-variant-numeric: tabular-nums;
  }
  .bigq .hint {
    flex: none;
    color: var(--fg-faint);
  }
  .bigq .sp {
    flex: 1;
  }
  .bigq .done {
    flex: none;
    padding: 2px 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg-dim);
    font-size: 11px;
    cursor: pointer;
  }
  .bigq .done:hover {
    color: var(--fg);
    border-color: var(--fg-faint);
  }
  .bigq kbd {
    margin-left: 4px;
    font: 10px var(--mono);
    opacity: 0.7;
  }
  .graph.big {
    flex: 1;
    width: auto;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    padding: 12px;
  }
  /* Centred both ways while it is smaller than the window. `margin: auto` in a
     flex box, not `align-items`/`justify-content: center`: centring that way
     pushes a drawing wider than the box past its left and top edges, where no
     scrolling reaches it. Auto margins drop to zero instead, and it scrolls from
     its start. `!important` beats the 4px margin that `natural` sets inline. */
  .graph.big {
    display: flex;
    flex-direction: column;
    cursor: grab;
  }
  /* A drag moves the drawing; it must not also select the names in it. */
  .graph {
    user-select: none;
  }
  .graph:global(.panning) {
    cursor: grabbing;
  }
  .graph.big :global(svg.reach) {
    flex: none;
    max-height: none;
    margin: auto !important;
  }

  /* The drawing's own colour is transparent. Everything in it sets its own
     colour, and something WebKit paints in the current colour drew a 1px line
     round the cycle graph — the text colour, so near-black, scaling with the
     zoom. Border, outline, focus and every shape were ruled out first; turning
     `color` green is what found it. */
  .graph :global(svg.reach) {
    color: transparent;
  }

  /* No focus outlines in a graph: a click focuses a function (`tabindex`) or
     the scrolling box, and a pinned function is how a click is marked. */
  .graph :global(*:focus),
  .graph :global(svg),
  .graph:focus,
  .res:focus {
    outline: none;
  }
  .graph :global([tabindex]:focus-visible .fn-hit) {
    stroke: var(--accent);
    stroke-width: 1.5;
  }

  /* A cycle's arrow is a way in to its call: a wide invisible stroke to aim at. */
  .graph :global(.edge-hit) {
    fill: none;
    stroke: transparent;
    stroke-width: 12;
    pointer-events: stroke;
    cursor: pointer;
  }

  /* The Woop's reach diagram, asked a question — its tokens, its rules. */
  .graph :global(svg.reach) {
    display: block;
    width: 100%;
    height: auto;
    /* Scaled down to fit the window, never cropped: the viewBox meets the box. */
    max-height: 62vh;
    margin: 4px 0 2px;
  }
  .graph :global(.bound) {
    fill: none;
    stroke: var(--line);
    stroke-width: 1.5;
  }
  .graph :global(.bound.ext) {
    stroke-dasharray: 4 4;
  }
  .graph :global(.bound-label) {
    font: 11px var(--mono);
    fill: var(--fg-faint);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .graph :global(.bound-label.lib) {
    fill: var(--mark);
  }
  .graph :global(.fn),
  .graph :global(.rfn) {
    cursor: pointer;
  }
  .graph :global(.fn-name) {
    font: 12.5px var(--mono);
    fill: var(--fg);
  }
  .graph :global(.fn-line) {
    font: 9.5px var(--mono);
    fill: var(--fg-faint);
  }
  .graph :global(.fn-hit),
  .graph :global(.rfn-hit) {
    fill: var(--bg-inset);
    opacity: 0;
  }
  .graph :global(.fn:hover .fn-hit),
  .graph :global(.rfn:hover .rfn-hit) {
    opacity: 1;
  }
  .graph :global(.pinned .fn-hit),
  .graph :global(.pinned .rfn-hit) {
    opacity: 1;
    fill: color-mix(in srgb, var(--ask) 14%, transparent);
  }
  .graph :global(.pinned .fn-name),
  .graph :global(.pinned .rfn-name) {
    font-weight: 600;
    fill: var(--fg);
  }
  .graph :global(.fn.new .fn-hit) {
    opacity: 1;
    fill: color-mix(in srgb, var(--ask) 16%, transparent);
  }
  .graph :global(.pierce) {
    fill: var(--code-bg);
    stroke: var(--fg-faint);
    stroke-width: 1.5;
  }
  .graph :global(.edge) {
    fill: none;
    stroke-linecap: round;
    stroke-width: 2;
    opacity: 0.5;
    transition: opacity 0.12s ease;
  }
  .graph :global(.edge.app) {
    stroke: var(--accent);
  }
  .graph :global(.edge.lib) {
    stroke: var(--mark);
  }
  .graph :global(.edge.std) {
    stroke: var(--fg-faint);
  }
  .graph :global(svg.focusing .edge) {
    opacity: 0.07;
  }
  /* Lit lines flow, so a pinned path keeps saying which way the calls go while
     you read the code it opened — the reach diagram's own trace. */
  .graph :global(svg.focusing .edge.lit) {
    opacity: 0.95;
    stroke-dasharray: 7 9;
    animation: qtrace var(--trace) linear infinite;
  }
  @keyframes qtrace {
    to {
      stroke-dashoffset: -32;
    }
  }
  .graph :global(.head) {
    opacity: 0;
  }
  .graph :global(svg.focusing .fn .fn-name) {
    opacity: 0.35;
  }
  .graph :global(svg.focusing .fn.lit .fn-name) {
    opacity: 1;
  }
  .graph :global(.mod-name) {
    font: 600 12px var(--mono);
  }
  .graph :global(.mod-name.app) {
    fill: var(--accent);
  }
  .graph :global(.mod-name.lib) {
    fill: var(--mark);
  }
  .graph :global(.mod-name.std) {
    fill: var(--fg-faint);
  }
  .graph :global(.mod-kind) {
    font-size: 9px;
    letter-spacing: 0.09em;
    text-transform: uppercase;
    fill: var(--fg-faint);
  }
  .graph :global(.rfn-name) {
    font: 11.5px var(--mono);
    fill: var(--fg-dim);
  }
  .graph :global(.dot.app) {
    fill: var(--accent);
  }
  .graph :global(.dot.lib) {
    fill: var(--mark);
  }
  .graph :global(.dot.std) {
    fill: var(--fg-faint);
  }
  .graph :global(svg.focusing .rfn-name) {
    opacity: 0.3;
  }
  .graph :global(svg.focusing .rfn.lit .rfn-name) {
    opacity: 1;
    fill: var(--fg);
  }
  .graph :global(svg.focusing .dot) {
    opacity: 0.18;
  }
  .graph :global(svg.focusing .rfn.lit .dot) {
    opacity: 1;
  }

  /* Reduced motion: nothing travels or washes; the arrowheads carry direction. */
  @media (prefers-reduced-motion: reduce) {
    .graph :global(svg.focusing .edge.lit) {
      animation: none;
      stroke-dasharray: none;
    }
    .graph :global(svg.focusing .head.lit) {
      opacity: 0.95;
    }
    .graph :global(.head.app) {
      fill: var(--accent);
    }
    .graph :global(.head.lib) {
      fill: var(--mark);
    }
    .graph :global(.head.std) {
      fill: var(--fg-faint);
    }
    .surface tr.new td,
    .rank tr.new td {
      animation: none;
    }
    .row.new {
      animation: none;
      background: color-mix(in srgb, var(--ask) 12%, transparent);
    }
  }
</style>
