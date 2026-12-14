<script lang="ts">
  import { mount, tick, unmount, untrack } from "svelte";
  import QueryCell from "$lib/components/QueryCell.svelte";
  import DiagramBlock from "$lib/components/DiagramBlock.svelte";
  import { diagramFence, emptyDiagram, parseDiagram, serializeDiagram } from "$lib/diagram";
  import type { IndexedModule } from "$lib/ipc";
  import type { Span } from "$lib/stores/focus.svelte";
  import { createMarkdownIt } from "$lib/markdownit";
  import { locate } from "$lib/select";
  import RefMenu from "$lib/components/RefMenu.svelte";
  import FontStepper from "$lib/components/FontStepper.svelte";
  import { fontSize } from "$lib/stores/fontSize.svelte";
  import { focus } from "$lib/stores/focus.svelte";
  import { byPath, hasModules, moduleOf, vocabulary } from "$lib/fileset";
  import { stillOpen } from "$lib/slash";
  import type { ReadingFile } from "$lib/ipc";

  let {
    markdown = $bindable(""),
    docId = null,
    title = "",
    files = [],
    current = null,
    known = [],
    labels = new Map(),
    dirty = false,
    onshowfile,
    onrefs,
    onreading,
    onside,
    explore,
    titlebar,
    opened = 0,
    gloom = true,
    canvas,
    index = [],
    onneed,
  }: {
    markdown: string;
    /** Which gloom this is, so the split can be remembered per gloom. */
    docId: number | null;
    /** The gloom's name — what an exported file is called by default. */
    title: string;
    /**
     * Every file loaded this session. A reference resolves only against a loaded
     * outline; the shell loads whatever the prose names, and this re-renders
     * when it lands.
     */
    files: ReadingFile[];
    /** Every module in the project — what decides whether a name is a reference. */
    known: string[];
    /** How each module is shown: its shortest unique name in the project. */
    labels: Map<string, string>;
    /** The file on screen in the code pane. */
    current: string | null;
    dirty: boolean;
    /**
     * Bring a file to the front. Awaited, because a selection is only meaningful
     * once the code pane is actually showing the file it refers to.
     */
    onshowfile?: (path: string) => Promise<void> | void;
    /** Which files the prose references — the sidebar marks those modules. */
    onrefs?: (paths: Set<string>) => void;
    /**
     * Read mode went on or off.
     *
     * The shell hides the explore drawer while reading: the drawer is what you
     * navigate by, and read mode is being walked *through* something. Reported
     * rather than shared as state because the pane owns the mode — two owners
     * would eventually disagree with the button about which is on.
     */
    onreading?: (on: boolean) => void;
    /**
     * Which side is on screen, so the band's wordmark can say it — reported, like
     * `onreading`, because the pane owns the switch.
     */
    onside?: (side: "woop" | "gloom") => void;
    /**
     * What you navigate the current file by, rendered at the top of this pane's
     * scroll container.
     *
     * A snippet rather than a sibling component, because the whole point is that
     * there is **one** scrollbar: surface, boundary, then your prose, in one
     * column you scroll down. Two scroll regions in one pane means neither can be
     * scrolled past, and a fixed-height band takes space from the thing this pane
     * is actually for.
     *
     * It also keeps read mode measuring the element it has always measured — and
     * the sections are hidden while reading, so the lead-in arithmetic sees the
     * same geometry it did before they existed.
     */
    explore?: import("svelte").Snippet;
    /**
     * The gloom's name and tags, as the note's title — under the controls, above
     * the prose, on the Gloom side only. A snippet because the shell owns renaming
     * and tagging; this pane only decides where it goes.
     */
    titlebar?: import("svelte").Snippet;
    /**
     * Bumped whenever a *different* reading is opened.
     *
     * The arrival animations have to be gated on something, because `html` is
     * derived from `markdown` and re-renders on every keystroke — an unguarded
     * stagger would re-cascade the surface block while you type, which is the
     * exact behaviour that makes people disable animation. This token changes
     * once per doc, so `.arriving` is on for one beat and then gone.
     */
    opened?: number;
    /**
     * A gloom is open. Without one the pane is all views — exploring, nothing
     * saved — and the place the note would be offers to start one. The pane stays
     * mounted either way, because it owns the reach diagram's hover and trace.
     */
    gloom?: boolean;
    /**
     * A diagram gloom: the Gloom side is this canvas instead of the note. There
     * is nothing to walk and no text to edit, so ▷ Gloom, Edit and the font
     * stepper stand down, and ⌘R / ⌘E do nothing. The Woop is unchanged.
     */
    canvas?: import("svelte").Snippet;
    /** The project's modules and their files — a diagram block's picker offers them. */
    index?: IndexedModule[];
    /** Read this file, so a diagram block's picker can offer its functions. */
    onneed?: (path: string) => void;
  } = $props();

  /**
   * Play the arrival animations once per reading.
   *
   * `.arriving` is what every "this just appeared" rule hangs off, so the class
   * is added on a new `opened` token and removed a beat later. Re-renders in
   * between — every keystroke — carry no class and therefore no animation.
   */
  $effect(() => {
    opened;
    const el = container;
    if (!el) return;
    el.classList.add("arriving");
    const off = setTimeout(() => el.classList.remove("arriving"), 900);
    // The invitation is pointed at *after* the page has settled. Both at once
    // reads as one busy event; sequenced, the second one is clearly pointing.
    const ping = setTimeout(pulseInvitation, 260);
    return () => {
      clearTimeout(off);
      clearTimeout(ping);
      el.classList.remove("arriving");
    };
  });

  /**
   * One ring around the Explain invitation, on a doc nobody has written in.
   *
   * Identified structurally rather than by a marker: the last paragraph of the
   * doc, containing nothing but emphasis. That is what a new gloom starts as — and
   * the moment you type a word it stops matching, which is exactly when the
   * nudge should stop. Nothing has to remember whether the doc is "fresh".
   */
  function pulseInvitation() {
    if (!container) return;
    const paras = container.querySelectorAll<HTMLElement>(":scope > p");
    const last = paras[paras.length - 1];
    const em = last?.firstElementChild;
    if (!last || last.children.length !== 1 || em?.tagName !== "EM") return;
    if (em.textContent?.trim() !== last.textContent?.trim()) return;

    last.classList.remove("invite-pulse");
    void last.offsetWidth;
    last.classList.add("invite-pulse");
    setTimeout(() => last.classList.remove("invite-pulse"), 1000);
  }

  const currentFile = $derived(byPath(files, current) ?? files[0] ?? null);

  /** Switch the code pane if a reference points somewhere else. */
  async function switchIfNeeded(path: string | null | undefined) {
    if (path && path !== current) await onshowfile?.(path);
  }

  /** The file a clicked element belongs to — every block carries `data-path`. */
  function ownerOf(el: HTMLElement): string | null {
    return el.closest<HTMLElement>("[data-path]")?.dataset.path ?? current;
  }

  // Scales the prose only — the blocks are data displays, not text, and keep
  // their own sizes so a table doesn't reflow when you nudge the reading size.
  const font = fontSize("docFontSize", 14);
  $effect(() => font.load());

  let editing = $state(false);
  let container = $state<HTMLDivElement | null>(null);

  /**
   * Woop or Gloom: the pane shows the views or the note, one at a time.
   *
   * It was a split for a while — views above, note below, a grip between them,
   * the height remembered per gloom — on the argument that writing *"…then it
   * hands off to `changeset/2`"* is the moment you want the surface in view. In
   * use the two halves were each too short to do their job, and the grip was one
   * more thing to manage. Two names made the choice clearer than a seam did: the
   * **Woop** is what the code shows you, the **Gloom** is what you make of it,
   * and you are in one or the other.
   *
   * Then the Woop became the FILE's (`mockup/flow.html`): every file has one,
   * shown by default, and with no gloom open it simply is this pane. With a
   * gloom open the gloom is the pane, and the file's Woop — asked for by the
   * code pane's Woop button or ⌘2 — is laid over it as a SHEET, the gloom's
   * edge left showing at the right as the way back (⌘3 and esc too). Swapping
   * the pane outright left the way back up in the band, far from where your
   * eyes were; a `Woop | Gloom` switch here made two peers of things that are
   * not — one is what the code shows, the other what you made of it.
   *
   * Not remembered per gloom any more: a gloom opens as itself, and a sheet you
   * left over it last week would be a surprise, not a place.
   */
  type Side = "woop" | "gloom";
  let side = $state<Side>("gloom");
  // A different gloom opens as itself, never under a sheet.
  $effect(() => {
    docId;
    side = "gloom";
  });

  /** Show one side. Exported: the shell owns ⌘2 / ⌘3, and Edit and read mode land on the Gloom. */
  export function show(to: Side) {
    if (!gloom) return;
    // Read mode walks the note; looking at the Woop is leaving it.
    if (to === "woop" && reading) toggleReading();
    side = to;
  }

  export function flip() {
    show(side === "gloom" ? "woop" : "gloom");
  }

  // Reads `side`, writes only the shell's state — never its own.
  $effect(() => onside?.(side));

  let body = $state<HTMLDivElement | null>(null);
  let pane = $state<HTMLDivElement | null>(null);
  let bandTop = $state(0);
  let bandEl = $state<HTMLDivElement | null>(null);

  // ---- scroll-driven reading ----------------------------------------------
  // The doc is the text and the code pane is the sticky graphic, which is the
  // exact geometry scrollytelling wants — so this is one wire, not a rewrite.
  // Only for modules: a config or a test suite is a directory, not a narrative.
  let reading = $state(false);

  /** With no gloom, the Woop IS the pane. */
  const showExplore = $derived(!!explore && !reading && !gloom);
  /** An open gloom is always rendered — under the sheet too, so a diagram keeps
   *  its canvas mounted and a node can be added while the Woop is up. */
  const showNote = $derived(gloom);
  /** The file's Woop, laid over the open gloom. */
  const sheet = $derived(gloom && side === "woop" && !reading && !!explore);
  const fileName = $derived(current ? current.split("/").pop() : "");
  /** Paragraphs carrying a reference, in prose order — the steps. */
  let steps = $state<HTMLElement[]>([]);
  /** Every reference the reading walks, in document order. */
  let stops = $state<HTMLElement[]>([]);
  /** Which block each stop lives in — what gets `.now` and the row tint. */
  let stopOwner = new Map<HTMLElement, HTMLElement>();
  /**
   * Read mode's spacers. **Siblings of `.doc`, never children.** `{@html}` is
   * that element's only child, and Svelte updates a sole `{@html}` with
   * `innerHTML =` — so spacers inserted into it were deleted by every
   * re-render, and a reference into another file re-renders the note. The page
   * jumped, the scroll clamped, and the reading fell back to the paragraph's
   * first reference: the second one in a paragraph could never be reached.
   */
  let leadEl = $state<HTMLElement | null>(null);
  let tailEl = $state<HTMLElement | null>(null);
  let activeStop = $state(-1);
  /**
   * Index of the chip that is current, not its signature.
   *
   * A name is not an identity: the same function can be referenced from three
   * paragraphs. Keying on the signature meant every duplicate lit up at once,
   * and clicking the third one scrolled back to the first.
   */
  let activeRef = $state<number | null>(null);

  // Any module anywhere in the reading is something to walk. A config script or
  // a test suite on its own is a directory, not a narrative.
  const canRead = $derived(hasModules(files));

  // ---- `/` to insert a reference --------------------------------------------
  // The function list costs nothing: the outline is already parsed. What this
  // buys is not having to remember an exact `name/arity` while writing prose.
  let editor = $state<HTMLTextAreaElement | null>(null);
  let mirror = $state<HTMLDivElement | null>(null);
  let menu = $state<RefMenu | null>(null);
  /** Caret offset of the `/` that opened the menu, or null when closed. */
  let slashAt = $state<number | null>(null);
  let slashQuery = $state("");
  let menuX = $state(0);
  let menuY = $state(0);
  /**
   * Which edge `menuY` measures from.
   *
   * Near the bottom of a long note there is no room below the caret, and the
   * menu was rendering off the end of the pane where `overflow: auto` clips it —
   * present every time, visible never. Anchoring by the *bottom* edge flips it
   * above the caret without anyone having to measure how tall it currently is.
   */
  let menuFlip = $state(false);

  /** RefMenu's own `max-height`. Flip when the menu cannot fit below the caret. */
  const MENU_MAX = 264;

  /**
   * Where the caret is, in pixels within the textarea.
   *
   * There is no API for this, so a hidden div mirrors the textarea's own
   * metrics, holds the text up to the caret, and a marker span at the end
   * reports its position. Fiddly, but the alternative is a menu that appears
   * somewhere unrelated to what you are typing.
   */
  function caretXY(): { x: number; y: number; flip: boolean } {
    if (!editor || !mirror) return { x: 0, y: 0, flip: false };
    const before = editor.value.slice(0, editor.selectionStart);
    mirror.textContent = before;
    const marker = document.createElement("span");
    marker.textContent = "\u200b";
    mirror.appendChild(marker);
    const m = marker.getBoundingClientRect();
    const box = editor.getBoundingClientRect();
    mirror.textContent = "";

    const top = m.top - box.top - editor.scrollTop;
    // Measured rather than assumed — a constant here would drift the moment the
    // editor's font size changed.
    const lineH = m.height || 22;
    const H = editor.clientHeight;
    const below = H - (top + lineH);
    // Only flip when there is genuinely more room the other way, so a short pane
    // doesn't bounce the menu upward into even less space.
    const flip = below < MENU_MAX && top > below;

    return {
      // Clamped, or a caret near the right edge puts a 268px menu off the side.
      x: Math.max(0, Math.min(m.left - box.left - editor.scrollLeft, editor.clientWidth - 276)),
      // Distance from the pane's bottom to the caret's top when flipped, so the
      // menu grows upward from the line you are typing on.
      y: flip ? H - top + 4 : top + lineH,
      flip,
    };
  }

  function closeMenu() {
    slashAt = null;
    slashQuery = "";
  }

  /** Re-read the query from the text, and close if the `/` context is gone. */
  function syncMenu() {
    if (slashAt === null || !editor) return;
    const caret = editor.selectionStart;
    if (caret <= slashAt) return closeMenu();
    const typed = editor.value.slice(slashAt + 1, caret);
    // A space ends it — `/` in ordinary prose must stay prose. `stillOpen` owns
    // that rule, so this and the menu cannot disagree.
    if (!stillOpen(typed)) return closeMenu();
    slashQuery = typed;
  }

  function onEditorInput() {
    syncMenu();
  }

  function onEditorKey(e: KeyboardEvent) {
    if (slashAt !== null && menu?.handleKey(e)) {
      e.preventDefault();
      return;
    }
    // Only at a word boundary, so a path or a date in prose doesn't open it.
    if (e.key === "/" && editor) {
      const before = editor.value.slice(0, editor.selectionStart);
      if (before === "" || /[\s(\[]$/.test(before)) {
        const at = editor.selectionStart;
        queueMicrotask(() => {
          const p = caretXY();
          menuX = p.x;
          menuY = p.y;
          menuFlip = p.flip;
          slashAt = at;
          slashQuery = "";
        });
      }
    }
  }

  /** Replace `/query` with the reference and put the caret after it. */
  /**
   * Put the reference in, and leave the caret **after** it.
   *
   * `await tick()`, not `queueMicrotask`. The textarea is `bind:value`, so
   * assigning `markdown` re-writes `.value` — and writing a textarea's value
   * resets its selection to 0. A microtask can run before Svelte has flushed that
   * write, in which case the caret was set and then thrown away, and you were
   * returned to the top of the note every time you inserted a reference. `tick`
   * resolves *after* the DOM update, which is the only moment the range sticks.
   */
  async function insertRef(text: string) {
    if (!editor || slashAt === null) return;
    const caret = editor.selectionStart;
    const at = slashAt;
    markdown = editor.value.slice(0, at) + text + editor.value.slice(caret);
    closeMenu();

    const to = at + text.length;
    await tick();
    editor?.focus();
    editor?.setSelectionRange(to, to);

  }

  const md = $derived(createMarkdownIt(files, current, known, labels));
  const html = $derived(md.render(markdown));

  /**
   * A reference: its span was already computed when it was resolved — every
   * clause, plus the @spec and @doc above, or the lines inside a function — so
   * it is used as it is rather than looked up again.
   */
  async function selectBlock(target: HTMLElement): Promise<boolean> {
    const row = target.closest<HTMLElement>(".doc code.ref[data-line]");
    if (!row) return false;

    const start = parseInt(row.dataset.line ?? "0", 10);
    if (start <= 0) return true;
    const end = parseInt(row.dataset.end ?? String(start), 10) || start;
    // A reference with no arity selects every arity, so a chip may carry several
    // spans.
    const spans = wholeModule(row) ? [] : (rangesOf(row) ?? [{ start, end }]);

    // A reference can point into any module of the project, so the pane has to
    // be showing the right file before the span means anything.
    const path = ownerOf(row);
    const crossed = !!path && path !== current;
    await switchIfNeeded(path);

    // The chip you clicked, not the first one that shares its name.
    activeRef = row.dataset.ref !== undefined ? Number(row.dataset.ref) : null;
    focus.path = path;
    const sig = row.dataset.sig ?? `line ${start}`;
    // Crossing a file is a move, never a toggle: arriving somewhere new and
    // being handed an empty selection would read as the click failing.
    if (crossed) focus.select(sig, spans);
    else focus.set(sig, spans);
    return true;
  }

  /**
   * A reference to a module itself (`Weather.Pipeline`) opens its file and
   * selects nothing. It carries the `defmodule` line so it is a step read mode
   * can walk, but highlighting that one line — and dimming the rest — claimed
   * the module *is* its first line. With no spans, `focus.sig` still names it, so
   * the chip is marked current; the code pane has nothing to dim or scroll to.
   */
  const wholeModule = (el: HTMLElement) => el.classList.contains("mod");

  /** `12-17,24-26` → two spans. Null when the element carries none. */
  function rangesOf(el: HTMLElement): { start: number; end: number }[] | null {
    const raw = el.dataset.ranges;
    if (!raw) return null;
    const spans = raw
      .split(",")
      .map((part) => part.split("-").map((n) => parseInt(n, 10)))
      .filter(([a, b]) => Number.isFinite(a) && Number.isFinite(b))
      .map(([a, b]) => ({ start: a, end: b }));
    return spans.length ? spans : null;
  }

  async function select(target: HTMLElement) {
    // The reach diagram's own functions carry data-sig.
    const row = target.closest<HTMLElement>(".lgtm-deps .fn[data-sig]");
    if (!row) return false;
    const sig = row.dataset.sig ?? "";
    // A block belongs to the file whose module it names, which may not be the
    // file on screen — the reach diagram of one module is still clickable while
    // you are standing in another.
    const path = ownerOf(row);
    const at = locate(sig, moduleOf(byPath(files, path) ?? currentFile));
    if (at) {
      const crossed = !!path && path !== current;
      await switchIfNeeded(path);
      // Clicked the diagram, so there is no particular chip in mind —
      // the first mention of that name is the reasonable one to light.
      const chip = container?.querySelector<HTMLElement>(
        `.doc code.ref[data-sig="${CSS.escape(sig)}"]`,
      );
      activeRef = chip?.dataset.ref !== undefined ? Number(chip.dataset.ref) : null;
      focus.path = path;
      if (crossed) focus.select(sig, at.ranges, at.related, at.spec, at.doc);
      else focus.set(sig, at.ranges, at.related, at.spec, at.doc);
    }
    return true;
  }

  // The rendered block is raw HTML, so rows are wired by delegation rather than
  // per-row handlers.
  async function onClick(e: MouseEvent) {
    const target = e.target as HTMLElement;
    const amb = target.closest<HTMLElement>(".doc code.ref.ambiguous");
    if (amb) return chooseFor(amb);
    if ((await selectBlock(target)) || (await select(target))) alignReading(target);
  }

  // ---- an ambiguous reference ----------------------------------------------
  // `Pipeline.run` with two Pipelines in the project is not wrong, it is
  // underspecified — so the click offers the candidates instead of guessing,
  // and the choice rewrites the TEXT to the full name. The note becomes exact,
  // which is the only fix that survives the next module called Pipeline.

  let choosing = $state<{
    text: string;
    written: string;
    candidates: string[];
    x: number;
    y: number;
  } | null>(null);

  function chooseFor(chip: HTMLElement) {
    const host = body?.getBoundingClientRect();
    const at = chip.getBoundingClientRect();
    choosing = {
      text: chip.dataset.text ?? "",
      written: chip.dataset.written ?? "",
      candidates: (chip.dataset.candidates ?? "").split(",").filter(Boolean),
      x: at.left - (host?.left ?? 0),
      y: at.bottom - (host?.top ?? 0) + (body?.scrollTop ?? 0) + 4,
    };
  }

  /**
   * Every occurrence of the same ambiguous text means the same thing, so all of
   * them are rewritten — leaving the second `Pipeline.run` dashed after you have
   * just said which Pipeline you meant would be asking the same question twice.
   */
  function choose(module: string) {
    if (!choosing) return;
    const { text, written } = choosing;
    const exact = module + text.slice(written.length);
    markdown = markdown.split("`" + text + "`").join("`" + exact + "`");
    choosing = null;
  }

  async function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && removing) {
      removing = null;
      return;
    }
    if (e.key === "Escape" && choosing) {
      choosing = null;
      return;
    }
    if (e.key !== "Enter" && e.key !== " ") return;
    const target = e.target as HTMLElement;
    const amb = target.closest<HTMLElement>(".doc code.ref.ambiguous");
    if (amb) {
      e.preventDefault();
      return chooseFor(amb);
    }
    // Prevented up front: the switch is awaited, and by the time it resolves the
    // default scroll a space bar causes has already happened.
    e.preventDefault();
    if ((await selectBlock(target)) || (await select(target))) alignReading(target);
  }

  // ---- the reach block ----------------------------------------------------
  // Hovering previews any function's connections; selecting one *pins* them, so
  // the picture still answers "what does this reach" while you are over in the
  // code reading it. Without pinning, the view you clicked for disappears the
  // moment the pointer moves away.

  /**
   * Every boundary diagram in the pane, not just the ones in your note.
   *
   * The reach sections above the note render the same `.lgtm-deps` markup, and
   * they live *outside* `.doc` — so a query rooted at the note found the one
   * place a diagram is now rarely written by hand and missed the one that is
   * always there. The trace and the arrival ring rendered correctly every time
   * and could never run.
   *
   * A list rather than the first hit, because a hand-written `/deps` block and
   * the section's diagram can both be on screen, and lighting one while the
   * other holds a stale selection is the two-mechanisms bug in miniature.
   */
  function reachHosts(): HTMLElement[] {
    // The whole pane, not the note: the Woop's diagram sits outside the note,
    // and over a gloom it sits in the sheet.
    return [...(pane?.querySelectorAll<HTMLElement>(".lgtm-deps") ?? [])];
  }

  function clearReach(host: HTMLElement) {
    for (const el of host.querySelectorAll(".lit, .on")) el.classList.remove("lit", "on");
  }

  /**
   * Land the arrival ring where the trace was heading.
   *
   * Timed rather than instant, so the hit reads as the *consequence* of the dash
   * getting there — firing both together says "two things lit up", which is the
   * static picture again with extra noise.
   *
   * Restarting a CSS animation needs the class off, a forced reflow, then the
   * class back on: without the reflow the browser coalesces both changes in one
   * frame and nothing runs at all.
   */
  let arriveTimer: ReturnType<typeof setTimeout> | null = null;
  function arriveAt(host: HTMLElement, targets: string[]) {
    if (arriveTimer) clearTimeout(arriveTimer);
    for (const el of host.querySelectorAll(".arrival.hit")) el.classList.remove("hit");
    if (!targets.length) return;

    arriveTimer = setTimeout(() => {
      for (const to of targets) {
        const ring = host.querySelector<SVGElement>(`.arrival[data-to="${CSS.escape(to)}"]`);
        if (!ring) continue;
        ring.classList.remove("hit");
        void (ring as unknown as HTMLElement).offsetWidth;
        ring.classList.add("hit");
      }
    }, 260);
  }

  function neutralReach(host: HTMLElement) {
    host.querySelector("svg")?.classList.remove("focusing");
    const readout = host.querySelector(".readout");
    if (readout) readout.innerHTML = `<span class="muted">${host.dataset.rest ?? ""}</span>`;
  }

  /**
   * `sig` is an identity — `name/arity`.
   *
   * `focus.sig` is the *display* form and ranges for default arguments
   * (`decode_message/1..2`), while an edge records its caller as the plain top
   * arity, which is what Rust writes. Narrowing here is what lets a selected
   * default-arg function hold its connections; the diagram had the same mismatch
   * and drew such a function as reaching nothing at all.
   */
  function paintFunction(host: HTMLElement, sig: string): boolean {
    const key = sig.replace(/\/\d+\.\.(\d+)$/, "/$1");
    const fn = host.querySelector<HTMLElement>(`.fn[data-fn="${CSS.escape(key)}"]`);
    if (!fn) return false;
    sig = key;

    host.querySelector("svg")?.classList.add("focusing");
    fn.classList.add("on");

    const edges = [...host.querySelectorAll<HTMLElement>(`.edge[data-from="${CSS.escape(sig)}"]`)];
    const targets = edges.map((e) => e.dataset.to ?? "");
    edges.forEach((e) => e.classList.add("lit"));
    for (const to of targets) {
      host.querySelector(`.rfn[data-to="${CSS.escape(to)}"]`)?.classList.add("lit");
      host
        .querySelector(`.head[data-from="${CSS.escape(sig)}"][data-to="${CSS.escape(to)}"]`)
        ?.classList.add("lit");
    }
    arriveAt(host, targets);

    const readout = host.querySelector(".readout");
    if (readout) {
      readout.innerHTML = targets.length
        ? `<b>${sig}</b> reaches ${targets.length} · ` +
          targets.map((t) => `<span class="muted">${t}</span>`).join(" &nbsp;")
        : `<b>${sig}</b> <span class="muted">reaches nothing — pure within this module</span>`;
    }
    return true;
  }

  function paintRemote(host: HTMLElement, rfn: HTMLElement) {
    const to = rfn.dataset.to ?? "";
    const callers = (rfn.dataset.callers ?? "").split("|").filter(Boolean);

    host.querySelector("svg")?.classList.add("focusing");
    rfn.classList.add("on", "lit");
    for (const c of callers) {
      host.querySelector(`.fn[data-fn="${CSS.escape(c)}"]`)?.classList.add("on");
      host
        .querySelector(`.edge[data-from="${CSS.escape(c)}"][data-to="${CSS.escape(to)}"]`)
        ?.classList.add("lit");
      host
        .querySelector(`.head[data-from="${CSS.escape(c)}"][data-to="${CSS.escape(to)}"]`)
        ?.classList.add("lit");
    }
    arriveAt(host, [to]);

    const readout = host.querySelector(".readout");
    if (readout) {
      readout.innerHTML =
        `<b>${to}</b> <span class="muted">called from</span> ` +
        callers.map((c) => `<b>${c}</b>`).join(" &nbsp;");
    }
  }

  /**
   * Repaint the block. `hovered` wins when the pointer is over something;
   * otherwise it falls back to the pinned selection, and only then to neutral.
   */
  function litReach(host: HTMLElement, hovered: HTMLElement | null) {
    clearReach(host);

    const fn = hovered?.closest<HTMLElement>(".fn");
    if (fn) {
      paintFunction(host, fn.dataset.fn ?? "");
      return;
    }
    const rfn = hovered?.closest<HTMLElement>(".rfn");
    if (rfn) {
      paintRemote(host, rfn);
      return;
    }
    // Nothing hovered: hold the selected function's connections, if it has any
    // here, so clicking through to the code doesn't discard the view.
    if (focus.active && paintFunction(host, focus.sig)) return;
    neutralReach(host);
  }

  /** The hand-over line, as a fraction of the pane — the scrollytelling convention. */
  const TRIGGER = 0.38;

  function triggerY(): number {
    if (!body) return 0;
    const box = body.getBoundingClientRect();
    return box.top + box.height * TRIGGER;
  }

  /**
   * Push the first step down so it starts just *below* the trigger.
   *
   * Measured rather than guessed: on a tall window the trigger line sits below
   * the first paragraph or two at rest, and without this the reading opens
   * already at step 2 — how far in depending on the monitor.
   *
   * The spacer goes at the **top of the doc**, not immediately before the first
   * step. Before the step it opened a hole between your title and the paragraph
   * under it — the same pixels, but read as a missing section rather than as a
   * margin, because a gap *between* two things looks like something was removed
   * from between them. Above everything it is just the note starting lower down
   * the page, which is what it always was.
   */
  function sizeLead() {
    const lead = leadEl;
    const tail = tailEl;
    if (!container || !body || !lead || !tail || !stops.length) return;

    if (!reading) {
      lead.style.height = "0px";
      tail.style.height = "0px";
      return;
    }

    const H = body.clientHeight;
    const paneTop = body.getBoundingClientRect().top;

    // Offset of the first step within the scrollable content, as if the lead
    // were not there — and independent of where the reader currently is.
    //
    // **Measured by subtracting the lead, never by collapsing it.** This used to
    // set the lead to 0, read, and set it back. Collapsing it (and the tail) for
    // that one read shrinks the content, the browser clamps `scrollTop` to the
    // shorter document, and restoring the heights does not restore the scroll —
    // on a note shorter than a pane, the clamp is all the way to 0. Every
    // re-measure threw the reader back towards the first reference.
    const firstOffset =
      stops[0].getBoundingClientRect().top - paneTop + body.scrollTop - lead.offsetHeight;
    lead.style.height = Math.max(0, H * TRIGGER + 16 - firstOffset) + "px";

    // The last stop has to be able to reach the trigger too. At the bottom of the
    // scroll there must be at least (1 - TRIGGER) of a pane below it, otherwise
    // it simply never fires — and how badly depends on the window height, so a
    // fixed fraction is not good enough.
    //
    // Measured from the last stop to the END OF THE CONTENT, not from the height
    // of the block it sits in. Those are the same number only when the last
    // reference is the first thing in the last block; when a final paragraph
    // names two functions, the second sits near the bottom of it, so the block's
    // height wildly overstates what is below the chip and the tail comes out
    // short by the difference. The tail sits outside `container`, so its
    // bottom is the content's end without it.
    const lastTop = stops[stops.length - 1].getBoundingClientRect().top;
    const below = container.getBoundingClientRect().bottom - lastTop;
    // Spreading stops apart can push the last one past its chip; the tail has to
    // cover that too, or the last reference on a crowded line never fires.
    const naturalLast = lastTop - paneTop + body.scrollTop;
    const drift = Math.max(0, (positionOf(stops.length - 1) ?? naturalLast) - naturalLast);
    tail.style.height = Math.max(0, H * (1 - TRIGGER) - below + drift) + "px";

    placeBand();
  }

  /**
   * Put the band where the trigger actually is.
   *
   * Split out of `sizeLead` and re-run on every scroll frame, because a single
   * measurement can be taken before the pane has its height — and when it is, the
   * band lands just under the header and stays there for the whole session, which
   * looks like a stray rule at the top of the page rather than an instrument. It
   * is two rects; running it per frame is cheaper than being wrong.
   */
  function placeBand() {
    if (!body || !pane) return;
    const b = body.getBoundingClientRect();
    if (b.height < 1) return; // not laid out yet — a later frame will get it
    bandTop = b.height * TRIGGER + (b.top - pane.getBoundingClientRect().top);
  }

  /**
   * Mark step `i` as current — on the block, and on the row that contains it.
   *
   * One helper because two call sites set this (scrolling and clicking), and they
   * were already required never to disagree about which reference is current.
   */
  function markNow(ref: HTMLElement | null | undefined) {
    for (const el of container?.querySelectorAll(".now") ?? []) el.classList.remove("now");
    const block = ref ? stopOwner.get(ref) : null;
    if (!block) return;
    block.classList.add("now");
    block.closest("li")?.classList.add("now");
  }

  /**
   * Every prose block, innermost last — the same list `markSteps` filters steps
   * out of, kept so the reading line can be located without re-querying the DOM
   * on every frame.
   */
  let prose: HTMLElement[] = [];
  let hereEl: HTMLElement | null = null;

  /**
   * Mark the block the reading line is actually *in*.
   *
   * A step only changes where a reference is, so between two referencing
   * paragraphs the highlight used to sit on the last one while the trigger was
   * three paragraphs further down — you were reading one block and a different
   * one was lit. `.here` follows the line; `.now` stays on the step, which is
   * what drives the code and what must not dim.
   *
   * Innermost wins, by taking the last block in document order that contains the
   * line: a parent `li` is listed before the `p` inside it.
   */
  function markHere() {
    const line = triggerY();
    let hit: HTMLElement | null = null;
    for (const b of prose) {
      const r = b.getBoundingClientRect();
      // Tops are non-decreasing in document order — a child block starts at or
      // after its parent — so everything past the line is past the line. Without
      // the break this reads every block's geometry on every scroll frame.
      if (r.top > line) break;
      if (r.bottom > line) hit = b;
    }
    if (hit === hereEl) return;
    for (const el of container?.querySelectorAll(".here") ?? []) el.classList.remove("here");
    hereEl = hit;
    if (!hit) return;
    hit.classList.add("here");
    hit.closest("li")?.classList.add("here");
  }

  /**
   * The reading advances by REFERENCE, not by block.
   *
   * A paragraph often names three functions in the order the code runs them, and
   * one step per block meant the first won and the other two were scenery: you
   * read "…then `changeset/2`, then `Repo.insert/1`" while the code sat on
   * `normalize/1` until the paragraph ended. Now each reference is its own stop,
   * so the code walks them in order while the block stays highlighted — which is
   * what the prose was describing all along.
   *
   * Blocks are still what gets marked (`.step`, `.now`, the row tint); they are
   * just no longer the unit of advance.
   */
  function stopAt(): number {
    if (!body) return -1;
    const line = body.scrollTop + body.clientHeight * TRIGGER;
    let hit = -1;
    stopPositions((i, pos) => {
      // Positions only grow, so the first one past the line ends the walk —
      // without the break this reads every chip's geometry on every frame.
      if (pos > line) return false;
      hit = i;
      return true;
    });
    return hit;
  }

  /**
   * The least scroll between two stops. Smaller than a line of read-mode prose
   * (16px × 1.75), so references on successive lines keep firing exactly where
   * they sit; only references that share a line are spread out.
   */
  const STOP_GAP = 24;

  /**
   * Where each stop fires, in scroll-content pixels, in document order.
   *
   * A stop fired when its chip's top crossed the line, which is right until two
   * references share a line of text: they cross in the same frame, the later one
   * wins, and the first is never shown — `startAtFirstStop` would select it and
   * the very next scroll event would skip past it. So positions are the chips'
   * own tops pushed apart to at least `STOP_GAP`: every reference gets its own
   * slice of scroll, in the order you read them, and a run of them on one line
   * is walked one by one. The drift that adds is absorbed again by the first
   * natural gap wider than the step, and the tail grows by whatever is left at
   * the end, so the last stop is still reachable.
   *
   * `visit` returns false to stop early.
   */
  function stopPositions(visit: (i: number, pos: number) => boolean) {
    if (!body) return;
    const top = body.getBoundingClientRect().top;
    const st = body.scrollTop;
    let prev = -Infinity;
    for (let i = 0; i < stops.length; i++) {
      const natural = stops[i].getBoundingClientRect().top - top + st;
      const pos = Math.max(natural, prev + STOP_GAP);
      if (!visit(i, pos)) return;
      prev = pos;
    }
  }

  function positionOf(i: number): number | null {
    let out: number | null = null;
    stopPositions((j, pos) => {
      if (j === i) out = pos;
      return j < i;
    });
    return out;
  }

  /**
   * Programmatic scrolls — entering, clicking, stepping — choose their stop
   * outright. A smooth scroll passes over every stop between where it starts and
   * where it lands, and letting each one fire would swap files under you on the
   * way; worse, the one it lands on would be decided by a rounding pixel rather
   * than by what was asked for. Until the scroll has settled, it steers.
   */
  let steerUntil = 0;

  /** Scroll so stop `i` sits on the line, and make it current. */
  function goToStop(i: number) {
    if (!body || i < 0 || i >= stops.length) return;
    const pos = positionOf(i);
    if (pos === null) return;
    steerUntil = performance.now() + 700;
    // +1, so the stop lands just past the line and the scroll agrees with it.
    body.scrollTo({ top: pos - body.clientHeight * TRIGGER + 1, behavior: "smooth" });
    applyStop(i);
  }

  /**
   * One reference forward or back — `↓`/`↑` or `j`/`k` while glooming. The
   * reading in the order you wrote it, one stop per key, whatever the layout:
   * the guarantee scrolling can only approximate.
   */
  export function stepRead(delta: number) {
    if (!reading || !stops.length) return;
    const from = activeStop < 0 ? (delta > 0 ? -1 : 0) : activeStop;
    goToStop(Math.min(stops.length - 1, Math.max(0, from + delta)));
  }

  let ticking = false;
  function onDocScroll() {
    if (!reading || ticking) return;
    ticking = true;
    requestAnimationFrame(() => {
      ticking = false;
      // The highlight tracks the line on every frame; the step only changes when
      // a new reference crosses. Two rates, because they answer two questions:
      // "where am I reading" and "what should the code be showing".
      placeBand();
      markHere();
      if (performance.now() < steerUntil) return;
      const i = stopAt();
      if (i === activeStop) return;
      applyStop(i);
    });
  }

  /**
   * Show stop `i`: select it in the code, mark its block, flash the band.
   *
   * Split out of the scroll handler because entering read mode has to do exactly
   * this without waiting for a scroll event — a smooth scroll may not fire one at
   * all if the note is already where it needs to be, and the reading would open
   * with the band in place and the code pane showing nothing.
   */
  function applyStop(i: number) {
    activeStop = i;

    // Before the first reference reaches the trigger the reading has not begun.
    if (i < 0) {
      focus.rest();
      activeRef = null;
      markNow(null);
      return;
    }
    {
      const ref = stops[i];
      if (!ref) return;
      const start = parseInt(ref.dataset.line ?? "0", 10);
      const end = parseInt(ref.dataset.end ?? "0", 10) || start;
      if (start > 0) {
        activeRef = Number(ref.dataset.ref ?? -1);
        const path = ref.dataset.path ?? current;
        const spans = wholeModule(ref) ? [] : (rangesOf(ref) ?? [{ start, end }]);
        // A reading crosses files, so a step may be a file swap and a selection.
        // The swap goes first — a span means nothing over the wrong source — and
        // `focus.step` is told the path so it can skip the crossfade, which has
        // nothing to fade between across two files.
        void (async () => {
          await switchIfNeeded(path);
          focus.step(ref.dataset.sig ?? `line ${start}`, spans, null, null, path);
        })();
      }

      // Only the block is marked here. The chip is marked by the selection
      // effect, keyed on focus.sig — one mechanism, so scrolling and clicking
      // can never disagree about which reference is current.
      markNow(ref);

      // And the band takes one flash, so the hand-over is something you *see*
      // happen rather than a line you infer. Only on an actual step change —
      // firing every scroll frame is noise, and noise is what gets animation
      // switched off.
      //
      // A transition, not keyframes: `.fire` snaps the opacity up in 40ms and
      // comes straight off again, so the slow fall is what you watch. Scroll
      // quickly and each step retargets from wherever the last one had faded to,
      // instead of restarting at full brightness — which is what keyframes did,
      // and why they needed a forced reflow to replay at all.
      if (bandEl) {
        bandEl.classList.add("fire");
        setTimeout(() => bandEl?.classList.remove("fire"), 40);
      }
    }
  }

  /**
   * Keep the reading in step with a click.
   *
   * Selecting something jumps the code, but leaves the doc wherever it was — so
   * you are reading paragraph two while the code shows step four, and the next
   * scroll event snaps back. Scrolling the matching paragraph up to the trigger
   * makes the click a move within the reading rather than a detour out of it.
   */
  function alignReading(clicked?: HTMLElement | null) {
    // `focus.sig` alone counts: a module reference selects no lines.
    if (!reading || !body || !focus.sig) return;

    // Prefer the reference that was actually clicked. Falling back to a search by
    // name lands on the first one carrying that signature, which is why clicking a
    // repeated reference used to scroll backwards.
    const chip = clicked?.closest<HTMLElement>("code.ref[data-line]");
    const i = chip
      ? stops.indexOf(chip)
      : stops.findIndex((r) => r.dataset.sig === focus.sig);
    if (i < 0) return; // selected something the prose never mentions

    // To the stop's own position, which is what the scroll handler will test it
    // against once the scroll settles. Scrolling the *block* to the line used to
    // put every chip on its first line past it at once, so the click and the
    // next scroll frame disagreed about which reference was current.
    goToStop(i);
  }

  /**
   * The two mode toggles, exported so a keyboard shortcut can reach them.
   *
   * The shell owns the window's keydown handler — it already does for ⌘T, ⌘K and
   * the rest — so it needs a way in rather than a second listener here that could
   * disagree with the buttons about state.
   */
  /** Returns whether read mode is on afterwards — the shell retries entering it. */
  export function toggleRead(): boolean {
    // Leaving is never gated. The conditions decide whether read mode can be
    // *entered* — a note with no references has nothing to walk — and gating the
    // exit on them too meant that anything which emptied `steps` mid-read (a
    // re-render landing between two files, a note edited elsewhere) locked you
    // in: the button vanished and ⌘R was refused by the same test.
    if (reading || (canRead && !editing && stops.length && !canvas)) toggleReading();
    return reading;
  }

  /** Returns whether the editor is open afterwards — the shell's key hint says so. */
  export function toggleEdit(): boolean {
    if (canvas) return false;
    if (editing) {
      editing = false;
      return false;
    }
    // Scroll-driven state while typing is chaos, so entering edit leaves read.
    editing = true;
    show("gloom");
    if (reading) toggleReading();
    return true;
  }

  function toggleReading() {
    reading = !reading;
    // Reading walks the Gloom, so it is what the pane shows — from the Hub's
    // ▷ Gloom or ⌘R alike, wherever the pane was.
    if (reading) side = "gloom";
    focus.reading = reading;
    onreading?.(reading);
    if (!reading) {
      activeStop = -1;
      focus.rest();
      for (const el of container?.querySelectorAll(".here") ?? []) el.classList.remove("here");
      hereEl = null;
    }
    // Wait for the class change to land before measuring.
    queueMicrotask(() => {
      sizeLead();
      activeStop = -2;
      onDocScroll();
      // And once more after the frame has actually been laid out. Entering read
      // mode changes the type and the spacing, so the height measured in the
      // microtask is the height the pane had a moment ago.
      requestAnimationFrame(() => {
        placeBand();
        if (reading) startAtFirstStop();
      });
    });
  }

  /**
   * Entering read mode begins the reading, rather than arming it.
   *
   * At rest the note sat above the trigger with nothing selected, on the grounds
   * that a reading has not begun until you scroll — which is right for *scrolling
   * past* the first paragraph and wrong for *pressing the button*. Pressing it is
   * the decision; the file should be showing the first thing your prose talks
   * about by the time you look left.
   *
   * The block is scrolled, not the chip: putting one sentence at the line and its
   * paragraph half off the top is the same mistake `alignReading` already avoids.
   */
  function startAtFirstStop() {
    // Through `goToStop`, so the first reference is selected and *stays*
    // selected: scrolling the block to the line put a second reference on the
    // same line past it too, and the next scroll event jumped straight there.
    goToStop(0);
  }

  // Re-measure whenever the content, the mode or the window changes.
  $effect(() => {
    stops;
    reading;
    queueMicrotask(sizeLead);
  });

  $effect(() => {
    const onResize = () => {
      sizeLead();
      activeStop = -2;
      onDocScroll();
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  });

  // Leaving the doc pane must not leave the app stuck in reading state — or the
  // drawer hidden with nothing left to un-hide it.
  $effect(() => () => {
    onreading?.(false);
    focus.reading = false;
  });

  function onMove(e: MouseEvent) {
    for (const reach of reachHosts()) litReach(reach, e.target as HTMLElement);
  }

  /**
   * After every render, find the paragraphs that carry a reference.
   *
   * **The first reference in a block is that block's step**; later ones in the
   * same paragraph stay clickable but do not re-trigger. Without that rule a
   * paragraph naming three functions fires three code scrolls inside about
   * 60px of scrolling, and they step on each other.
   */
  $effect(() => {
    html;
    if (!container) {
      steps = [];
      stops = [];
      stopOwner = new Map();
      return;
    }
    // Every block that carries a reference — but a reference can sit inside more
    // than one of them, and only the INNERMOST may own it as a step.
    //
    // Two shapes make that happen, and both are ordinary markdown:
    //
    //   a *loose* list      `<li><p>ref</p></li>`  — li and p both match
    //   a *nested* list     `<li>ref<ul><li>ref</li></ul></li>`
    //
    // Left alone, a loose three-item list becomes six steps and every second
    // scroll does nothing. Taking the innermost owner fixes that, and handles
    // nesting properly at the same time: a parent keeps whatever reference it
    // holds directly, and the child keeps its own.
    const SEL = "code.ref[data-line]";
    const blocks = [...container.querySelectorAll<HTMLElement>("p, li, blockquote")];
    prose = blocks;
    hereEl = null;
    const carriers = blocks.filter((b) => b.querySelector(SEL));
    const allRefs = [...container.querySelectorAll<HTMLElement>(`.doc ${SEL}`)];

    // Carriers come out in document order, so for any reference the LAST carrier
    // containing it is the innermost one.
    const owner = new Map<HTMLElement, HTMLElement>();
    for (const r of allRefs) {
      const chain = carriers.filter((b) => b.contains(r));
      if (chain.length) owner.set(r, chain[chain.length - 1]);
    }

    // The first reference a block owns is its step; the rest stay clickable.
    const lead = new Map<HTMLElement, HTMLElement>();
    for (const r of allRefs) {
      const own = owner.get(r);
      if (own && !lead.has(own)) lead.set(own, r);
    }

    let n = 0;
    for (const r of allRefs) {
      // A stable per-render index, so duplicates of one name stay distinct.
      r.dataset.ref = String(n++);
    }

    // Every reference is a stop, and each knows the block it is in. `.mention`
    // used to mark "not this block's step" and is gone with the idea: a second
    // reference in a paragraph is the next thing the reading walks, not scenery.
    stops = allRefs;
    stopOwner = owner;

    const found = carriers.filter((b) => lead.has(b));
    for (const b of found) {
      b.classList.add("step");
      // In a loose list the step is the inner <p>, but the *row* is the <li>.
      // Marking it lets the row dim and highlight as one thing — otherwise the
      // number in the gutter stays bright while the text beside it fades.
      const row = b.closest("li");
      if (row && row !== b) row.classList.add("steprow");
    }
    steps = found;

    // Re-render wipes the marks — put them back.
    //
    // `md` depends on `current`, so crossing a file re-renders the whole note.
    // The scroll handler does not fire (nothing scrolled) and `activeStop` has
    // not changed, so `.now` was never re-applied: the step you had just walked
    // into went to 45% and stayed there, while `.here` came back on the next
    // frame and tinted it.
    //
    // **`untrack` is load-bearing.** This effect WRITES `steps`; reading
    // `activeStop` and `reading` here made it re-run on every scroll step, and
    // each run rebuilt `steps` as a fresh array, which re-ran the measuring
    // effect, which resized the lead and tail spacers, which moved the content
    // under the reader, which fired the scroll handler again. A loop through the
    // DOM rather than through the signal graph — so `effect-audit.py` cannot see
    // it (the read and the write are different `$state`s) and the symptom is a
    // pinned main thread: read mode that will not exit, because nothing responds.
    untrack(() => {
      // Which chip is current survives a re-render while reading. This used to be
      // reset to null on every render, and a step into another file IS a render
      // (`md` depends on `current`) — so the current chip lost its colour exactly
      // when it pointed elsewhere, which in a list of one module per line was
      // every step. Indices are per render but in document order, and a
      // re-render while reading changes no text, so stop `i` is still chip `i`.
      activeRef = reading && activeStop >= 0 ? activeStop : null;
      if (!reading) return;
      // Marked here as well as by the selection effect: that one may already
      // have run for this render, before these chips had their `data-ref`, and
      // an unchanged `activeRef` will not run it again.
      allRefs.forEach((r, i) => r.classList.toggle("active", i === activeStop));
      placeBand();
      // `allRefs`, not `stops` — the same array, but reading the local keeps this
      // effect free of a read of the state it just wrote, which is the shape the
      // audit looks for and the shape that bites.
      markNow(allRefs[activeStop]);
      markHere();
    });

    // Which files the prose actually reaches — the sidebar marks their modules,
    // which is what the file set used to be, now derived from what you wrote.
    const reached = new Set<string>();
    for (const r of container.querySelectorAll<HTMLElement>(".doc code.ref[data-path]")) {
      if (r.dataset.path) reached.add(r.dataset.path);
    }
    // A diagram reports its own (the shell reads its nodes); this empty note
    // must not overwrite that with nothing.
    if (!canvas) onrefs?.(reached);
  });

  // ---- Gloom-lang ---------------------------------------------------------
  // A ```query fence renders as a `.gq` mount point (markdownit.ts) and a live
  // QueryCell is mounted into each after every render. **Moved, never
  // remounted**: a sole `{@html}` owns its parent's children, so every render
  // wipes the hosts out of the DOM — they are put back into the new mount points,
  // matched by the query they hold, so a pin or a half-typed query survives the
  // note re-rendering around it (which a reference into another file does).

  // A ```diagram fence is the same idea with a canvas in it (DiagramBlock): a
  // diagram among the prose, references and queries, stored as its JSON.
  type Kind = "query" | "diagram";
  type Cell = { comp: ReturnType<typeof mount>; kind: Kind; committed: string; index: number };
  // Bookkeeping only this code reads — plain, never $state.
  const cells = new Map<HTMLElement, Cell>();
  /** A `+ Woop` just inserted at this source line: mount it focused. */
  let pendingFocus: number | null = null;
  /** The diagram block last clicked into — where *Add to "…"* puts a reference. */
  let lastDiagram: HTMLElement | null = null;

  function placeQueries() {
    if (!container) return;
    const slots = [...container.querySelectorAll<HTMLElement>(".gq, .gd")];
    const used = new Set<HTMLElement>();
    const free = (h: HTMLElement) => !used.has(h);
    slots.forEach((slot, i) => {
      const kind: Kind = slot.classList.contains("gd") ? "diagram" : "query";
      const content = (kind === "diagram" ? slot.dataset.json : slot.dataset.q) ?? "";
      const hosts = [...cells.keys()].filter((h) => free(h) && cells.get(h)!.kind === kind);
      let host =
        hosts.find((h) => cells.get(h)!.committed === content && cells.get(h)!.index === i) ??
        hosts.find((h) => cells.get(h)!.committed === content);
      if (!host) {
        const h = document.createElement("div");
        h.className = kind === "diagram" ? "gdhost" : "gqhost";
        slot.appendChild(h);
        const comp = kind === "diagram" ? mountDiagram(h, content) : mountQuery(h, slot, content);
        cells.set(h, { comp, kind, committed: content, index: i });
        host = h;
      }
      cells.get(host)!.index = i;
      used.add(host);
      if (host.parentElement !== slot) slot.appendChild(host);
    });
    for (const [h, cell] of cells) {
      if (used.has(h)) continue;
      void unmount(cell.comp);
      cells.delete(h);
      if (lastDiagram === h) lastDiagram = null;
    }
  }

  function mountQuery(h: HTMLElement, slot: HTMLElement, q: string) {
    const auto = pendingFocus !== null && Number(slot.dataset.from) === pendingFocus;
    if (auto) pendingFocus = null;
    return mount(QueryCell, {
      target: h,
      props: {
        query: q,
        form: slot.dataset.form === "graph" ? "graph" : "list",
        autofocus: auto,
        onchange: (nq: string, form: "list" | "graph") => rewriteQuery(h, nq, form),
        onremove: () => askRemove(h),
        onopen: openQueryAt,
      },
    });
  }

  /** The note's own files, modules and names — getters, so the canvas follows them. */
  function mountDiagram(h: HTMLElement, json: string) {
    h.addEventListener("pointerdown", () => (lastDiagram = h));
    return mount(DiagramBlock, {
      target: h,
      props: {
        json,
        get title() {
          return title;
        },
        get files() {
          return files;
        },
        get known() {
          return known;
        },
        get labels() {
          return labels;
        },
        get index() {
          return index;
        },
        get current() {
          return current;
        },
        onchange: (j: string) => rewriteDiagram(h, j),
        onremove: () => askRemove(h),
        onshowfile: (p: string) => switchIfNeeded(p),
        onneed: (p: string) => onneed?.(p),
      },
    });
  }

  /**
   * `×` on a query or a diagram asks first: it takes the block out of the note,
   * and the note has no undo past the editor's. An empty one — a query with
   * nothing typed, a canvas with nothing on it — goes without asking: there is
   * nothing to lose, and a question about nothing is one more click for nothing.
   */
  let removing = $state<{ host: HTMLElement; kind: Kind; what: string } | null>(null);
  function askRemove(host: HTMLElement) {
    const cell = cells.get(host);
    if (!cell) return;
    const empty = cell.kind === "query" ? !cell.committed.trim() : parseDiagramCount(cell.committed) === 0;
    if (empty) return removeQuery(host);
    const what =
      cell.kind === "query"
        ? cell.committed.split("\n").map((l) => l.trim()).join(" ")
        : `${parseDiagramCount(cell.committed)} node${parseDiagramCount(cell.committed) === 1 ? "" : "s"}`;
    removing = { host, kind: cell.kind, what };
  }
  function confirmRemove() {
    if (removing) removeQuery(removing.host);
    removing = null;
  }
  const parseDiagramCount = (json: string) => parseDiagram(json).nodes.length;

  /** On <body>, so the pane's own transforms and clipping cannot touch the dialog. */
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  /** A diagram changed: rewrite exactly its fence. */
  function rewriteDiagram(host: HTMLElement, json: string) {
    const at = fenceOf(host);
    const cell = cells.get(host);
    if (!at || !cell) return;
    cell.committed = json;
    const lines = markdown.split("\n");
    lines.splice(at[0], at[1] - at[0], ...diagramFence(json));
    markdown = lines.join("\n");
  }

  /**
   * *Add to "…"* from the code pane, in a note: into the diagram block last
   * clicked into, if there is one on the page. False when there is none, and
   * the reference goes into the text as before.
   */
  export function addToDiagram(ref: string): boolean {
    const cell = lastDiagram && cells.get(lastDiagram);
    if (!cell || !lastDiagram?.isConnected) return false;
    (cell.comp as { addRef?: (r: string) => void }).addRef?.(ref);
    return true;
  }

  // After every render. Reads `html`; writes the DOM and plain bookkeeping only.
  $effect(() => {
    html;
    editing;
    untrack(placeQueries);
  });
  $effect(() => () => {
    for (const cell of cells.values()) void unmount(cell.comp);
    cells.clear();
  });

  /** The fence a host sits in, as source lines `[from, to)`. */
  function fenceOf(host: HTMLElement): [number, number] | null {
    const slot = host.closest<HTMLElement>(".gq, .gd");
    if (!slot) return null;
    return [Number(slot.dataset.from), Number(slot.dataset.to)];
  }

  /** A query was run, or its form changed: rewrite exactly its fence. */
  function rewriteQuery(host: HTMLElement, q: string, form: "list" | "graph") {
    const at = fenceOf(host);
    const cell = cells.get(host);
    if (!at || !cell) return;
    cell.committed = q;
    const lines = markdown.split("\n");
    const fence = ["```query" + (form === "graph" ? " graph" : ""), ...q.split("\n"), "```"];
    lines.splice(at[0], at[1] - at[0], ...fence);
    markdown = lines.join("\n");
  }

  function removeQuery(host: HTMLElement) {
    const at = fenceOf(host);
    if (!at) return;
    const lines = markdown.split("\n");
    // Take one blank line with it, or the paragraphs around it drift apart.
    const end = lines[at[1]]?.trim() === "" ? at[1] + 1 : at[1];
    lines.splice(at[0], end - at[0]);
    markdown = lines.join("\n");
  }

  /** `+ Woop` / `+ Diagram`: an empty fence after source line `line`. A query mounts focused. */
  function addQuery(line: number, kind: Kind = "query") {
    const lines = markdown.split("\n");
    while (lines.length && lines[lines.length - 1].trim() === "" && line >= lines.length) lines.pop();
    const at = Math.min(line, lines.length);
    const before = at > 0 && lines[at - 1].trim() !== "" ? [""] : [];
    const after = at < lines.length && lines[at].trim() !== "" ? [""] : [];
    const fence = kind === "diagram" ? diagramFence(serializeDiagram(emptyDiagram())) : ["```query", "```"];
    lines.splice(at, 0, ...before, ...fence, ...after);
    if (kind === "query") pendingFocus = at + before.length;
    markdown = lines.join("\n");
    plusAt = null;
  }

  /** A result, opened: the file, then its lines — as a reference does. */
  async function openQueryAt(path: string, spans: Span[], sig: string, related: Span[] = []) {
    await switchIfNeeded(path);
    focus.path = path;
    focus.select(sig, spans, related);
  }

  /**
   * `+ Woop` follows the pointer down the note: under the top-level block it is
   * over, between it and the next. One floating button rather than a gap after
   * every block, because the note's HTML is markdown-it's and owns its children.
   */
  let plusAt = $state<{ top: number; line: number } | null>(null);

  function onNoteMove(e: MouseEvent) {
    if (!container || !body || reading || editing) return;
    let el = e.target as HTMLElement | null;
    if (el?.closest(".adds")) return;
    while (el && el.parentElement !== container) el = el.parentElement;
    const to = el?.dataset.to ?? el?.closest<HTMLElement>(".gq, .gd")?.dataset.to;
    if (!el || to === undefined) return;
    // After the last block, the end's own `+ Woop` is already there — one, not two.
    if (el === container.lastElementChild) return void (plusAt = null);
    const r = el.getBoundingClientRect(), b = body.getBoundingClientRect();
    plusAt = { top: r.bottom - b.top + body.scrollTop - 2, line: Number(to) };
  }

  // Mark the focused row, so both panes show the same selection — and repaint
  // the reach block, so a selection pins its connections. Depends on `html` too:
  // re-rendering the doc wipes these classes, and they have to be put back.
  $effect(() => {
    const sig = focus.sig;
    html;
    activeRef;
    if (!container) return;

    // The diagram has one row per signature, so matching by name is right there.
    for (const el of container.querySelectorAll(".lgtm-deps .fn")) {
      el.classList.toggle("active", focus.active && (el as HTMLElement).dataset.sig === sig);
    }
    // Chips are not: the same name can appear in five paragraphs, and only the
    // one being read is current.
    // A module chip is current with no lines selected — it selects none — so
    // for it the name is enough.
    for (const el of container.querySelectorAll<HTMLElement>(".doc code.ref[data-ref]")) {
      const on = focus.active || (!!sig && wholeModule(el) && el.dataset.sig === sig);
      el.classList.toggle("active", on && el.dataset.ref === String(activeRef));
    }
    for (const host of reachHosts()) litReach(host, null);
  });
</script>

<div
  class="pane"
  class:reading
  class:dark={reading}
  class:reading-surface={reading}
  bind:this={pane}
>
  {#if reading}
    <!-- Where one paragraph hands over to the next. Quiet on purpose: it makes
         the mechanic legible without becoming a debug overlay. -->
    <div class="band" style:top="{bandTop}px" bind:this={bandEl}>
      <span class="tag">Glooming</span>
    </div>
  {/if}
  <!-- The strip is controls and nothing else.
       It used to open with `impact_stage.ex.md`, which named a file that does not
       exist — the note is a row in a database, and the `.md` was an invention. The
       gloom's name is in the band above and the source file's name is on the pane
       beside it, so the only thing this row was adding was a third name for the
       same reading. -->
  <!-- One header. Woop | Gloom first, where the row starts: it decides what
       everything after it is about. On the Gloom the note's controls follow;
       on the Woop nothing does. The note's controls never sit over the views.
       With no gloom open it is an empty strip, kept so this pane's content
       starts level with the code pane's. -->
  <div class="panehead">
    {#if !gloom}
      <!-- No switch: with no gloom open the Woop is the whole pane, and its
           header says whose Woop it is. -->
      <span class="wword">Woop</span>
      {#if fileName}<span class="wfile">{fileName}</span>{/if}
    {/if}
    {#if showNote && canvas}
      {#if dirty}<span class="dot" title="unsaved"></span>{/if}
    {:else if showNote}
      {#if dirty}<span class="dot" title="unsaved"></span>{/if}
      {#if reading || (canRead && !editing && stops.length)}
        <button
          class="btn icon read"
          class:on={reading}
          onclick={toggleReading}
          title={reading
            ? "Stop glooming — back to the note (⌘R or esc)"
            : "Gloom: walk the code in the order your prose takes it (⌘R)"}
        >
          <!-- What the click does, like a player's button: ▷ Gloom starts it,
               ■ Stop ends it. It said ▶ Glooming while running, which named the
               state you were already in and left the way out unsaid. The
               trigger band's tag still says Glooming — that is the state. -->
          {reading ? "■ Stop" : "▷ Gloom"}
        </button>
      {/if}
      <span class="spacer"></span>
      <!-- One button, not two: the label is what the click DOES. -->
      <button class="btn icon" onclick={toggleEdit} title="⌘E">
        {editing ? "Preview" : "Edit"}
      </button>
      <!-- Last, as in the code pane's header: the same control in the same place
           on both sides of the window. -->
      <FontStepper {font} label="text" />
    {/if}
  </div>

  <!-- Two regions, one shown at a time. `body` — what read mode measures and
       what the scroll handler listens to — is the NOTE's scroller, so every
       measurement in here still describes the thing being read. -->
  {#if showNote && titlebar}
    {@render titlebar()}
  {/if}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="panebody"
    style:--doc-font="{font.value}px"
    onmousemove={onMove}
    onmouseleave={() => {
      for (const reach of reachHosts()) litReach(reach, null);
    }}
  >
    {#if showExplore}
      <div class="exploreregion">
        {@render explore?.()}
      </div>
    {/if}

    {#if showNote && canvas}
      <div class="canvasregion">
        {@render canvas()}
      </div>
    {/if}

    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="noteregion"
      class:hidden={!showNote || !!canvas}
      bind:this={body}
      onscroll={onDocScroll}
      onmousemove={onNoteMove}
      onmouseleave={() => (plusAt = null)}
    >
    {#if editing}
      <div class="editwrap">
        <textarea
          class="raw"
          bind:this={editor}
          bind:value={markdown}
          spellcheck="false"
          oninput={onEditorInput}
          onkeydown={onEditorKey}
          onblur={closeMenu}
          onscroll={closeMenu}
        ></textarea>
        <!-- metrics twin for locating the caret; never visible -->
        <div class="mirror" bind:this={mirror} aria-hidden="true"></div>
        {#if slashAt !== null && canRead}
          <RefMenu
            bind:this={menu}
            entries={vocabulary(files, current, labels)}
            query={slashQuery}
            x={menuX}
            y={menuY}
            flip={menuFlip}
            onpick={insertRef}
            onclose={closeMenu}
          />
        {/if}
      </div>
    {:else}
      <!-- The sections are rendered ONCE, in the region above the grip. This
           branch used to render them too, from when the pane was one column. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="reading-lead" bind:this={leadEl}></div>
      <div
        class="doc"
        class:reading
        bind:this={container}
        onclick={onClick}
        onkeydown={onKey}
      >
        {@html html}
      </div>
      {#if gloom && !reading && !canvas}
        {#if plusAt}
          {@const line = plusAt.line}
          <div class="adds" style:top="{plusAt.top}px">
            <button class="addq" onclick={() => addQuery(line)} title="Ask the code a question here — Gloom-lang">+ Woop</button>
            <button class="addq" onclick={() => addQuery(line, "diagram")} title="Draw a diagram here">+ Diagram</button>
          </div>
        {/if}
        <div class="adds end">
          <button class="addq" onclick={() => addQuery(Infinity)} title="Ask the code a question — Gloom-lang">+ Woop</button>
          <button class="addq" onclick={() => addQuery(Infinity, "diagram")} title="Draw a diagram">+ Diagram</button>
        </div>
      {/if}
      <div class="reading-tail" bind:this={tailEl}></div>
      {#if removing}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div
          class="confirm"
          use:portal
          onclick={(e) => e.target === e.currentTarget && (removing = null)}
          onkeydown={(e) => e.key === "Escape" && (e.stopPropagation(), (removing = null))}
        >
          <div class="cbox" role="alertdialog" aria-label="Remove this {removing.kind === 'query' ? 'Woop' : 'diagram'}?">
            <p class="ct">Remove this {removing.kind === "query" ? "Woop" : "diagram"}?</p>
            <p class="cw"><code>{removing.what}</code></p>
            <p class="cs">
              {removing.kind === "query"
                ? "The question goes from the note. The code is not touched — a query never holds any."
                : "Its nodes, notes and lines go from the note. The code is not touched."}
            </p>
            <div class="cb">
              <button onclick={() => (removing = null)}>Keep it</button>
              <!-- svelte-ignore a11y_autofocus -->
              <button class="danger" onclick={confirmRemove} autofocus>Remove</button>
            </div>
          </div>
        </div>
      {/if}
      {#if choosing}
        <div class="choose" style:left="{choosing.x}px" style:top="{choosing.y}px">
          <p>
            <code>{choosing.written}</code> is {choosing.candidates.length} modules. Pick one —
            the note will store its full name.
          </p>
          {#each choosing.candidates as c (c)}
            <button onclick={() => choose(c)}>{c}{choosing.text.slice(choosing.written.length)}</button>
          {/each}
        </div>
      {/if}
    {/if}
    </div>
  </div>

  {#if sheet}
    <!-- The gloom's edge, showing past the sheet: its own paper and ink, not a
         tinted bar — it IS the gloom, underneath, and the way back to it. -->
    <button class="edge" onclick={() => show("gloom")} title="Back to your gloom (esc · ⌘3)">
      <svg viewBox="0 0 16 12" aria-hidden="true">
        {#if canvas}
          <rect x="5" y=".75" width="6" height="3.5" rx="1" /><rect x=".75" y="7.75" width="6" height="3.5" rx="1" />
          <rect x="9.25" y="7.75" width="6" height="3.5" rx="1" /><path d="M8 4.25 L3.75 7.75 M8 4.25 L12.25 7.75" />
        {:else}
          <path d="M1 1.5h12M1 5.5h9M1 9.5h11" />
        {/if}
      </svg>
      <span>{title || "Your gloom"}</span>
    </button>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="sheet"
      onmousemove={onMove}
      onmouseleave={() => {
        for (const reach of reachHosts()) litReach(reach, null);
      }}
    >
      <div class="sheethead">
        <span class="wword">Woop</span>
        {#if fileName}<span class="wfile">{fileName}</span>{/if}
      </div>
      <div class="exploreregion">
        {@render explore?.()}
      </div>
    </div>
  {/if}
</div>

<style>
  .pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
    position: relative;
  }
  /* The candidates for an ambiguous reference. Anchored under the chip, inside
     the note's own scroller, so it scrolls with the sentence it is about. */
  .choose {
    position: absolute;
    z-index: 30;
    min-width: 240px;
    max-width: 360px;
    padding: 5px;
    background: var(--bg-raised);
    border: 1px solid var(--line);
    border-radius: 8px;
    box-shadow: 0 12px 32px rgba(10, 12, 16, 0.24);
  }
  .choose p {
    margin: 2px 6px 6px;
    font-size: 11px;
    line-height: 1.45;
    color: var(--fg-dim);
  }
  .choose code {
    font-family: var(--mono);
    color: var(--priv);
  }
  .choose button {
    display: block;
    width: 100%;
    text-align: left;
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--fg);
    background: transparent;
    border: 0;
    border-radius: 5px;
    padding: 5px 8px;
    cursor: pointer;
  }
  .choose button:hover {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }
  .band {
    position: absolute;
    left: 0;
    right: 0;
    height: 0;
    z-index: 3;
    pointer-events: none;
    /* 30% gold measured 1.9:1 on Nocturne — a hairline nobody could find, and on
       a tinted step less than that. 60% is 3.9:1: still a hairline, still not a
       debug overlay, but *there*. */
    border-top: 1px solid color-mix(in srgb, var(--read) 60%, transparent);
  }
  /* The line says where; the tag says what.
     A hairline crossing the pane reads as part of the page — a rule under a
     heading, a divider you drew. Named at its left edge it is an instrument: the
     height at which the reading hands over to the code. It replaces an unlabelled
     tick, which was findable but still needed explaining. */
  .band .tag {
    position: absolute;
    /* On the right, where it is out of the prose's way: the text starts at the
       left margin, so a tag there sat in front of the first word of whatever line
       the trigger happened to cross. */
    right: 0;
    top: -8px;
    padding: 1px 8px 2px;
    border-radius: 999px 0 0 999px;
    background: var(--read);
    color: var(--read-ink);
    font-family: var(--sans);
    font-size: 8.5px;
    font-weight: 600;
    line-height: 1.55;
    letter-spacing: 0.13em;
    text-transform: uppercase;
  }
  /* One flash per step. Without it the band shows you *where* the hand-over
     happens but never *that* it happened — which is the difference between "the
     code changed on its own" and "I did that by scrolling". Drawn on ::after so
     the hairline itself never moves. */
  .band::after {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: -1px;
    height: 1.5px;
    background: var(--read);
    opacity: 0;
  }
  /* A transition, not keyframes.
     Keyframes restart from zero; a transition retargets from wherever it
     currently is — and this fires on every read-mode step, so scrolling quickly
     through a note restarted it over and over. The `remove → reflow → add` dance
     that used to be needed to replay it was the symptom, not the fix.
     `.fire` snaps the opacity up in 40ms and the class comes straight off, so the
     slow fall below is what you actually see. */
  .band::after {
    transition: opacity var(--ring) var(--ease-out);
  }
  .band:global(.fire)::after {
    opacity: 0.85;
    transition-duration: 0.04s;
  }
  /* Read mode's surface is `.dark` for the semantic colours plus
     `.reading-surface` for a warm set of neutrals — both live in app.css, and
     nothing about it is declared here beyond the transition, so the surface
     fades rather than snapping.
     It is a third surface on purpose: the doc pane is warm paper in light mode,
     so its lights-out form should still be warm, and it has to be tellable from
     the app's own cool dark at a glance. Because only the neutrals are
     overridden, "current"/"public"/"private" keep meaning the same thing in both
     panes. */
  /* A level above the paper, not the same paper.
     This strip carries the note's name and every control that acts on it, and it
     was the same colour as the prose underneath — so it read as the first line of
     the document rather than as chrome. */
  .panehead {
    background: var(--doc-raised);
    border-bottom-color: var(--doc-line);
    transition: background 0.3s ease;
  }
  /* Controls that read as controls.
     On the raised strip each one sits on the paper colour with a border of its
     own — an inset chip on a raised bar. Before this they were transparent text
     that happened to be clickable, which is fine in a toolbar and wrong here:
     this strip is the only place the note's modes live.

     `:not(.read)` because it carries its own gold fill and would lose it to a
     scoped selector. */
  .panehead .btn:not(.read),
  .panehead :global(.fontsize) {
    background: var(--doc-bg);
    border-color: var(--doc-line);
    box-shadow: var(--shadow);
  }
  .panehead .btn:not(.read):hover:not(:disabled) {
    background: var(--sel);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    color: var(--accent);
  }
  /* Preview / Edit is the most-read fact in the strip, so the active half is
     accent-tinted rather than one grey sitting next to another. */
  /* Read mode keeps its gold — it is the one control here that changes what
     scrolling *does*, so it gets weight and, when on, a fill that lifts. */
  .panehead .btn.read {
    font-weight: 600;
  }
  .panehead .btn.read.on {
    box-shadow: 0 1px 5px color-mix(in srgb, var(--read) 40%, transparent);
  }
  /* The only control here that reports a *problem*, so it is filled: the others
     are things you may do, this is a thing you should. */
  .panehead .spacer + * {
    margin-left: 2px;
  }
  /* The stack: explore, the grip, the note. Only the two regions scroll — the
     container itself must not, or the grip would scroll away from the split it
     controls. */
  .panebody {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--doc-bg);
    color: var(--doc-fg);
    transition:
      background 0.3s ease,
      color 0.3s ease;
  }
  /* The navigation half is WARM, like everything else in this pane.
     Two tries failed here and both failed the same way — by being a different
     *hue* rather than a different level. A grey mix read as dirty paper; a teal
     wash read as a green panel dropped into a warm room, arguing with the gold
     `▷ Gloom` sits in and with the header above it. This pane is warm paper and
     warm chrome; the navigation half is simply more of the chrome, one step
     deeper than the header so the two are distinguishable but related.

     `--read` at 9% rather than `--doc-raised` flat: same warmth, 1.12:1 against
     the note instead of 1.09:1, which is the difference between a step you can
     see and one you can only measure. Teal stays where it means something — the
     boundary's outside, the gloom band, the file button. */
  .exploreregion {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: contain;
    background: color-mix(in srgb, var(--read) 9%, var(--doc-bg));
  }
  /* `+ Woop` and `+ Diagram`: a pair of pills on the line between two blocks,
     and one pair at the end. */
  .adds {
    position: absolute;
    left: 50%;
    z-index: 4;
    display: flex;
    gap: 6px;
    transform: translate(-50%, -50%);
  }
  /* Right after the last block — the note's own bottom room moves below them,
     or they sat a screen-edge away from what they add to. */
  .adds.end {
    position: static;
    transform: none;
    justify-content: center;
    margin: 4px 30px 40px;
    opacity: 0.75;
  }
  .doc:not(.reading):has(+ .adds.end) {
    padding-bottom: 6px;
  }
  .adds.end:hover {
    opacity: 1;
  }
  .addq {
    padding: 1px 10px;
    border: 1px solid color-mix(in srgb, var(--ask) 45%, var(--doc-line));
    border-radius: 999px;
    background: var(--doc-bg);
    color: var(--ask);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }
  .addq:hover {
    background: color-mix(in srgb, var(--ask) 8%, var(--doc-bg));
  }

  .confirm {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: grid;
    place-items: center;
    background: rgba(10, 14, 18, 0.38);
  }
  .cbox {
    width: min(420px, calc(100vw - 32px));
    padding: 16px 18px 14px;
    border-radius: 12px;
    background: var(--bg);
    color: var(--fg);
    box-shadow: 0 24px 60px rgba(10, 12, 16, 0.35);
    font-size: 13px;
  }
  .cbox p {
    margin: 0 0 8px;
  }
  .ct {
    font-weight: 600;
    font-size: 14px;
  }
  .cw code {
    display: block;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--bg-inset);
    font: 12px var(--mono);
    overflow-wrap: anywhere;
  }
  .cs {
    color: var(--fg-dim);
  }
  .cb {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 12px;
  }
  .cb button {
    padding: 5px 12px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg-raised);
    color: var(--fg);
    font-size: 12px;
    cursor: pointer;
  }
  .cb .danger {
    border-color: transparent;
    background: var(--priv);
    color: #fff;
    font-weight: 600;
  }
  .noteregion {
    flex: 1;
    min-height: 0;
    overflow: auto;
    /* The ambiguity chooser is anchored inside it, so it scrolls with the text. */
    position: relative;
    background: var(--doc-bg);
    color: var(--doc-fg);
    transition:
      background 0.3s ease,
      color 0.3s ease;
  }
  .noteregion.hidden {
    display: none;
  }
  /* A diagram's canvas takes the whole region the note would have. */
  /* The Woop's name in the header, as the band's wordmark is set. */
  .wword {
    font-family: var(--display);
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.24em;
    margin-right: -0.24em;
    text-transform: uppercase;
    color: var(--read);
  }
  .wfile {
    margin-left: 8px;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--fg-dim);
  }

  /* The file's Woop over an open gloom: a sheet laid from the code's side,
     settling short of the gloom's edge. */
  .sheet {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    right: 34px;
    z-index: 20;
    display: flex;
    flex-direction: column;
    background: color-mix(in srgb, var(--read) 9%, var(--doc-bg));
    border-right: 1px solid var(--line);
    box-shadow: 8px 0 22px rgba(16, 24, 40, 0.14);
    animation: sheetIn var(--wipe) var(--ease-drawer);
    transition: transform 0.26s var(--ease-drawer);
  }
  .sheethead {
    flex: none;
    height: 32px;
    display: flex;
    align-items: center;
    padding: 0 12px;
    background: var(--doc-raised);
    border-bottom: 1px solid var(--doc-line);
  }
  .sheet .exploreregion {
    flex: 1;
  }
  @keyframes sheetIn {
    from {
      transform: translateX(-28px);
      opacity: 0;
    }
  }
  @keyframes sheetFade {
    from {
      opacity: 0;
    }
  }
  /* Hovering the edge pulls the sheet back a little — a preview of going back. */
  .pane:has(.edge:hover) .sheet {
    transform: translateX(-22px);
  }
  .edge {
    position: absolute;
    top: 0;
    bottom: 0;
    right: 0;
    width: 56px;
    z-index: 19;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    padding: 12px 10px 12px 0;
    border: 0;
    background: var(--doc-bg);
    color: var(--fg-dim);
    cursor: pointer;
    transition: color 0.15s ease;
  }
  .edge:hover {
    color: var(--doc-fg);
  }
  .edge svg {
    flex: none;
    width: 14px;
    height: 11px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    opacity: 0.7;
  }
  .edge span {
    writing-mode: vertical-rl;
    font-family: var(--serif);
    font-size: 13px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-height: 70%;
  }
  @media (prefers-reduced-motion: reduce) {
    /* The sheet still arrives — as a fade — and never moves. */
    .sheet {
      animation: sheetFade var(--fast) ease;
      transition: none;
    }
    .pane:has(.edge:hover) .sheet {
      transform: none;
    }
    .edge {
      transition: none;
    }
  }
  .canvasregion {
    flex: 1;
    min-height: 0;
    display: flex;
    position: relative;
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--priv);
    display: inline-block;
  }
  /* Read mode keeps its gold — it is the one control here that changes what
     scrolling *does*, so it gets weight and, when on, a fill that lifts. */
  .panehead .btn.read {
    font-weight: 600;
  }
  .panehead .btn.read.on {
    box-shadow: 0 1px 5px color-mix(in srgb, var(--read) 40%, transparent);
  }
  /* The only control here that reports a *problem*, so it is filled: the others
     are things you may do, this is a thing you should. */
  .panehead .spacer + * {
    margin-left: 2px;
  }
  .panebody {
    flex: 1;
    overflow: auto;
    background: var(--doc-bg);
    color: var(--doc-fg);
    transition:
      background 0.3s ease,
      color 0.3s ease;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--priv);
    display: inline-block;
  }
  .editwrap {
    position: relative;
    height: 100%;
  }
  /* The mirror must match the textarea in every metric that affects where a
     glyph lands — font, size, line height, padding, width, wrapping. Any drift
     and the caret measurement is silently wrong. */
  .mirror,
  .raw {
    font-family: var(--mono);
    /* One control scales both views. The ratio is the one the two defaults
       already had — 12.5px of mono reads about the same size as 14px of prose —
       so stepping keeps the relationship rather than converging on one number.
       Both selectors MUST keep identical metrics or the caret measurement that
       positions the `/` menu goes wrong, which is why they share this block. */
    font-size: calc(var(--doc-font, 14px) * 0.89);
    line-height: 1.7;
    padding: 26px 30px;
    white-space: pre-wrap;
    overflow-wrap: break-word;
    box-sizing: border-box;
  }
  .mirror {
    position: absolute;
    inset: 0;
    visibility: hidden;
    pointer-events: none;
    overflow: hidden;
  }
  .raw {
    display: block;
    width: 100%;
    height: 100%;
    resize: none;
    border: 0;
    outline: none;
    background: var(--doc-bg);
    color: var(--doc-fg);
  }

  .doc {
    /* Enough tail room to clear the window edge, not a screenful of nothing. */
    padding: 26px 30px 40px;
    position: relative;
    /* The base the prose is measured against. Only the text elements below use
       `em`; every block keeps absolute sizes, because they are data displays
       and should not reflow when you nudge the reading size. */
    font-size: var(--doc-font, 14px);
  }
  /* Prose keeps a readable measure; the visual blocks take the whole pane, so
     widening the window actually buys you a bigger picture. Capping the doc
     itself left dead space to the right of every diagram. */
  :global(.doc > p),
  :global(.doc > h1),
  :global(.doc > h2),
  :global(.doc > blockquote),
  :global(.doc > ul),
  :global(.doc > ol) {
    max-width: 760px;
  }

  /* The rendered doc is injected HTML, so these rules are global. */
  :global(.doc h1) {
    font-size: 1.43em;
    margin: 0 0 6px;
    letter-spacing: -0.01em;
    color: var(--doc-fg);
  }
  :global(.doc h2) {
    font-size: 0.93em;
    text-transform: uppercase;
    letter-spacing: 0.1em;
    color: var(--fg-faint);
    margin: 30px 0 10px;
  }
  :global(.doc p) {
    color: var(--fg-dim);
    font-size: 1em;
    line-height: 1.7;
    margin: 0 0 14px;
  }
  /* ---- lists ----
     A reading is usually a numbered list of steps, and a step is the unit read
     mode walks — so a list item is a **row**, not a line of prose with a bullet
     in front of it. Ordinary markdown, styled: nothing new to type, and the same
     text still reads correctly pasted into a PR comment.

     The marker lives in the gutter the row's own left padding leaves, so a
     wrapped second line aligns with the first rather than tucking under the
     number. */
  :global(.doc ul),
  :global(.doc ol) {
    margin: 0 0 14px;
    padding: 0;
    list-style: none;
    counter-reset: step;
  }
  :global(.doc li) {
    position: relative;
    padding: 5px 10px 5px 34px;
    margin: 1px 0;
    border-radius: 7px;
    border-left: 2px solid transparent;
    color: var(--fg-dim);
    line-height: 1.65;
    transition: background 0.12s ease;
  }
  :global(.doc li:hover) {
    background: color-mix(in srgb, var(--fg) 4%, transparent);
  }
  /* A loose list wraps each item's text in a paragraph. It must not bring the
     paragraph's own margins into the row. */
  :global(.doc li > p) {
    margin: 0;
  }
  :global(.doc li > p + p) {
    margin-top: 8px;
  }
  :global(.doc li > ul),
  :global(.doc li > ol) {
    margin: 4px 0 0;
  }

  :global(.doc ol > li) {
    counter-increment: step;
  }
  :global(.doc ol > li::before) {
    content: counter(step);
    position: absolute;
    left: 0;
    top: 5px; /* the row's own padding-top */
    width: 24px;
    text-align: right;
    font-family: var(--mono);
    font-size: 0.82em;
    font-weight: 600;
    /* 0.82em × 2.01 = 1.65em of the row — the same line box the content has, so
       the number's baseline sits with the text's at every doc font size instead
       of drifting the moment the stepper is nudged. */
    line-height: 2.01;
    color: var(--fg-faint);
  }

  /* Depth carries in the marker as well as the indent, so a sub-point still
     reads as one at a glance when the indent is only 34px. Filled square, then
     hollow circle, then a dash — three levels is more than any reading needs. */
  :global(.doc ul > li::before) {
    content: "";
    position: absolute;
    left: 13px;
    /* Centred on the first line: 5px padding + half a 1.65em line box, less half
       the dot. In `em` so it tracks the font size rather than being a constant
       that is only right at 14px. */
    top: calc(2.5px + 0.825em);
    width: 5px;
    height: 5px;
    border-radius: 1.5px;
    background: var(--fg-faint);
  }
  :global(.doc ul ul > li::before) {
    background: transparent;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1.5px var(--fg-faint);
  }
  :global(.doc ul ul ul > li::before) {
    width: 6px;
    height: 1.5px;
    border-radius: 0;
    background: var(--fg-faint);
    box-shadow: none;
  }

  :global(.doc blockquote) {
    margin: 0 0 20px;
    padding: 0 0 0 14px;
    border-left: 2px solid var(--line);
    color: var(--fg-dim);
    font-style: italic;
  }
  :global(.doc code) {
    font-family: var(--mono);
    font-size: 0.86em;
    background: var(--bg-inset);
    padding: 1px 5px;
    border-radius: 4px;
    color: var(--fg-dim);
  }

  @media (prefers-reduced-motion: reduce) {

    /* And the transient ones: each keeps its END state, so the ring still says
       "here", the underline is still drawn, and a step still marks its band. */
    :global(.doc p.invite-pulse::after) {
      animation: none;
      opacity: 0.35;
    }
    :global(.doc code.ref.active::after) {
      animation: none;
      transform: scaleX(1);
    }
    .band::after,
    .band:global(.fire)::after {
      transition: none;
    }
    :global(.lgtm-deps svg.focusing .edge.lit) {
      stroke-dasharray: none;
      animation: none;
    }
    :global(.lgtm-deps .arrival.hit) {
      animation: none;
    }
  }

  /* ---- the lgtm:deps block ----
     The boundary. Ported from mockup/deps.html — if these drift, that file is
     the contract. Colours come from the app's tokens, one per reach. */
  :global(.lgtm-deps) {
    border: 1px solid var(--doc-line);
    border-radius: 8px;
    background: var(--code-bg);
    box-shadow: var(--shadow);
    overflow: hidden;
    margin: 0 0 22px;
  }
  :global(.lgtm-deps.empty) {
    padding: 18px;
    color: var(--fg-faint);
    font-size: 12.5px;
  }
  :global(.lgtm-deps svg) {
    display: block;
    width: 100%;
    height: auto;
  }

  :global(.lgtm-deps .bound) {
    fill: none;
    stroke: var(--line);
    stroke-width: 1.5;
  }
  :global(.lgtm-deps .bound-label) {
    font-family: var(--mono);
    font-size: 11px;
    fill: var(--fg-faint);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  :global(.lgtm-deps .fn) {
    cursor: pointer;
  }
  :global(.lgtm-deps .fn-name) {
    font-family: var(--mono);
    font-size: 12.5px;
    fill: var(--fg);
  }
  /* Reaching nothing is information too: pure functions stay quiet. */
  :global(.lgtm-deps .fn.pure .fn-name) {
    fill: var(--fg-faint);
  }
  :global(.lgtm-deps .fn-line) {
    font-family: var(--mono);
    font-size: 9.5px;
    fill: var(--fg-faint);
  }
  :global(.lgtm-deps .fn-hit) {
    fill: var(--bg-inset);
    opacity: 0;
  }
  :global(.lgtm-deps .fn:hover .fn-hit),
  :global(.lgtm-deps .fn.on .fn-hit) {
    opacity: 1;
  }
  /* `.on` is hover, `.active` is the selection shared with the code pane —
     they coexist, so they must not look the same. */
  :global(.lgtm-deps .fn.active .fn-hit) {
    opacity: 1;
    fill: var(--sel);
  }
  :global(.lgtm-deps .fn.active .fn-name) {
    fill: var(--accent);
    font-weight: 600;
  }

  /* The puncture — where a call leaves the module. */
  :global(.lgtm-deps .pierce) {
    fill: var(--code-bg);
    stroke: var(--fg-faint);
    stroke-width: 1.5;
  }

  :global(.lgtm-deps .edge) {
    fill: none;
    stroke-linecap: round;
    opacity: 0.5;
    transition: opacity 0.12s ease;
  }
  :global(.lgtm-deps .edge.app) {
    stroke: var(--accent);
  }
  :global(.lgtm-deps .edge.lib) {
    stroke: var(--mark);
  }
  :global(.lgtm-deps .edge.std) {
    stroke: var(--fg-faint);
  }
  :global(.lgtm-deps svg.focusing .edge) {
    opacity: 0.07;
  }
  :global(.lgtm-deps svg.focusing .edge.lit) {
    opacity: 0.95;
    /* The dash TRAVELS, outward. This is the only thing in the block that can
       say which way the call goes — a static boundary shows you *that*
       create_user/1 connects to Repo.insert/1, never that it reaches out. */
    stroke-dasharray: 7 9;
    animation: trace var(--trace) linear infinite;
  }
  @keyframes trace {
    to {
      stroke-dashoffset: -32;
    }
  }

  /* The arrowhead is the reduced-motion stand-in for the travelling dash:
     hidden while the dash is doing the job, and the only thing carrying
     direction once motion is off. */
  :global(.lgtm-deps .head) {
    opacity: 0;
  }
  @media (prefers-reduced-motion: reduce) {
    :global(.lgtm-deps svg.focusing .head.lit) {
      opacity: 0.95;
    }
    :global(.lgtm-deps .head.app) {
      fill: var(--accent);
    }
  }

  /* The hit on arrival: one ring, timed to land when the trace would have got
     there. Scaled by transform on a fill-box origin — `r` is not reliably
     animatable, and this needs no geometry from the renderer. */
  :global(.lgtm-deps .arrival) {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.5;
    opacity: 0;
    transform-box: fill-box;
    transform-origin: center;
  }
  :global(.lgtm-deps .arrival.hit) {
    animation: arrive var(--ring) var(--ease-out) both;
  }
  @keyframes arrive {
    0% {
      opacity: 0.9;
      transform: scale(0.6);
    }
    70% {
      opacity: 0.18;
      transform: scale(2.6);
    }
    100% {
      opacity: 0;
      transform: scale(3);
    }
  }

  :global(.lgtm-deps .mod-name) {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 600;
  }
  :global(.lgtm-deps .mod-name.app) {
    fill: var(--accent);
  }
  :global(.lgtm-deps .mod-name.lib) {
    fill: var(--mark);
  }
  :global(.lgtm-deps .mod-name.std) {
    fill: var(--fg-faint);
  }
  :global(.lgtm-deps .mod-kind) {
    font-size: 9px;
    letter-spacing: 0.09em;
    text-transform: uppercase;
    fill: var(--fg-faint);
  }
  :global(.lgtm-deps .rfn) {
    cursor: pointer;
  }
  :global(.lgtm-deps .rfn-name) {
    font-family: var(--mono);
    font-size: 11.5px;
    fill: var(--fg-dim);
  }
  :global(.lgtm-deps .rfn-hit) {
    fill: var(--bg-inset);
    opacity: 0;
  }
  :global(.lgtm-deps .rfn:hover .rfn-hit),
  :global(.lgtm-deps .rfn.on .rfn-hit) {
    opacity: 1;
  }
  :global(.lgtm-deps svg.focusing .rfn-name) {
    opacity: 0.3;
  }
  :global(.lgtm-deps svg.focusing .rfn.lit .rfn-name) {
    opacity: 1;
    fill: var(--fg);
  }
  :global(.lgtm-deps .dot.app) {
    fill: var(--accent);
  }
  :global(.lgtm-deps .dot.lib) {
    fill: var(--mark);
  }
  :global(.lgtm-deps .dot.std) {
    fill: var(--fg-faint);
  }
  :global(.lgtm-deps svg.focusing .dot) {
    opacity: 0.18;
  }
  :global(.lgtm-deps svg.focusing .rfn.lit .dot) {
    opacity: 1;
  }

  :global(.lgtm-deps .readout) {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 12px;
    border-top: 1px solid var(--line-soft);
    background: var(--bg-inset);
    font-size: 11.5px;
    color: var(--fg-dim);
    min-height: 32px;
  }
  :global(.lgtm-deps .readout b) {
    font-family: var(--mono);
    color: var(--fg);
    font-weight: 600;
  }
  :global(.lgtm-deps .readout .muted) {
    color: var(--fg-faint);
  }

  /* ---- arrival: the invitation ----
     A doc you have not written in has an empty Explain section, and that
     emptiness is the whole nudge of the tool — so the ring expands from the
     invitation rather than from the pane. "A file arrived" is decoration; you
     know, you just opened it. "You, here" is not.

     Once. An infinite pulse around the thing you are about to type into would
     be unbearable inside a minute. */
  :global(.doc p.invite-pulse) {
    position: relative;
  }
  :global(.doc p.invite-pulse::after) {
    content: "";
    position: absolute;
    inset: -7px -9px;
    border-radius: 8px;
    border: 1.5px solid var(--accent);
    pointer-events: none;
    animation: ring var(--ring) var(--ease-out) both;
  }
  @keyframes ring {
    0% {
      opacity: 0.9;
      transform: scale(0.985);
    }
    70% {
      opacity: 0.14;
      transform: scale(1.02);
    }
    100% {
      opacity: 0;
      transform: scale(1.03);
    }
  }

  /* ---- scroll-driven reading ----
     Inline code that names something in this file. No new syntax: the markdown
     stays portable, which is why references are backticks and not `{{…}}`. */
  :global(.doc code.ref) {
    /* A reference is prose, so it scales with the prose. */
    font-size: 0.89em;
    cursor: pointer;
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--accent);
    border-bottom: 1.5px solid transparent;
    /* Deliberately NOT transitioning the fill. Fading it meant the outgoing
       chip was still blue while the incoming one lit, so two references looked
       current at once — which reads as a glitch. The overlap belongs in the
       code pane, where it means something; here the hand-over is instant. */
    transition: border-color 0.2s ease;
  }
  /* Not on an active chip: it already has an underline wiping in, and both at
     once is two lines under one word. */
  :global(.doc code.ref:not(.active):hover) {
    border-bottom-color: var(--accent);
  }

  /* The arrival. An underline wipes in from the left on the chip that just
     became current — and ONLY on that one. The outgoing chip loses its state in
     the same frame, which is the rule the comment above is about: animating the
     fill left two references looking current at once. */
  :global(.doc code.ref) {
    position: relative;
  }
  :global(.doc code.ref::after) {
    content: "";
    position: absolute;
    left: 2px;
    right: 2px;
    bottom: -2.5px;
    height: 1.5px;
    border-radius: 1px;
    background: var(--accent);
    transform: scaleX(0);
    transform-origin: left;
  }
  :global(.doc code.ref.active::after) {
    animation: wipe var(--fast) var(--ease-out) forwards;
  }
  @keyframes wipe {
    to {
      transform: scaleX(1);
    }
  }
  :global(.doc code.ref.active) {
    background: var(--accent);
    color: #fff;
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent);
  }
  /* Points into a different file of the reading. Clicking it swaps the code
     pane, which is a bigger move than scrolling — so it is worth being able to
     see it coming. Marked with a leading edge rather than a different colour:
     the meaning is still "a reference", and colour already means public /
     private / current elsewhere. */
  :global(.doc code.ref.away) {
    border-left: 2px solid color-mix(in srgb, var(--accent) 45%, transparent);
    padding-left: 3px;
    border-top-left-radius: 2px;
    border-bottom-left-radius: 2px;
  }
  :global(.doc code.ref.away.active) {
    border-left-color: #fff;
  }
  /* The code moved out from under the explanation. Say so — never fall back to
     plain text and lose the fact quietly. */
  :global(.doc code.ref.broken) {
    background: color-mix(in srgb, var(--priv) 12%, transparent);
    color: var(--priv);
    text-decoration: line-through;
    cursor: not-allowed;
  }
  /* Underspecified, not wrong: `Pipeline.run` with two Pipelines in the project.
     Dashed in the private amber — the colour that already means "look again" —
     and clickable, because the fix is one choice away. */
  :global(.doc code.ref.ambiguous) {
    background: transparent;
    color: var(--priv);
    border: 1px dashed color-mix(in srgb, var(--priv) 60%, transparent);
    cursor: pointer;
  }
  :global(.doc code.ref.ambiguous::after) {
    display: none;
  }
  /* A module, not a function in one: the step opens the file and names it. In
     the gloom's teal, which is the hue of "the shape of the codebase". */
  :global(.doc code.ref.mod:not(.active)) {
    color: var(--gloom-deep);
    background: color-mix(in srgb, var(--gloom-deep) 10%, transparent);
  }

  /* Read mode sets the type, not just the colours.
     A book face, a longer line-height and a slightly larger size — the three
     things that separate reading from scanning. The size is derived from
     `--doc-font` rather than fixed, so the A−/A+ stepper still works: a serif at
     the same px looks smaller than the sans it replaces, and 1.14 is what puts
     the default 14px back at the 16px the mockup was judged at.

     Only the prose. Blocks keep their absolute sizes and their mono, because a
     data display that reflows when you change the reading size is a table
     behaving like text. */
  :global(.doc.reading p),
  :global(.doc.reading li),
  :global(.doc.reading blockquote) {
    font-family: var(--book);
    font-size: calc(var(--doc-font, 14px) * 1.14);
    line-height: 1.75;
  }
  :global(.doc.reading h1),
  :global(.doc.reading h2),
  :global(.doc.reading h3) {
    font-family: var(--book);
    letter-spacing: -0.01em;
  }
  /* A book face carries a slightly narrower measure than a sans at the same
     size: the same 62–66 characters, in less room. */
  :global(.doc.reading > p),
  :global(.doc.reading > blockquote),
  :global(.doc.reading > ol),
  :global(.doc.reading > ul) {
    max-width: 62ch;
  }
  /* Inline code inside reading prose is still mono, and has to come down a step
     or it out-sizes the serif around it. */
  :global(.doc.reading code) {
    font-size: 0.82em;
  }

  :global(.doc.reading p.step),
  :global(.doc.reading li.step),
  :global(.doc.reading blockquote.step) {
    /* 250ms, inside the 300ms UI budget. This fires on every step as you scroll,
       and at 350ms the dim was still catching up with the next paragraph. */
    transition: opacity 0.25s var(--ease-in-out);
  }
  :global(.doc.reading .step:not(.now)) {
    opacity: 0.45;
  }
  /* When the step is a paragraph inside a list item, the ROW carries the
     dimming — and the block inside it must not dim again, or the two multiply
     to 0.2 and the text goes almost invisible. */
  :global(.doc.reading li.steprow:not(.now)) {
    opacity: 0.45;
  }
  :global(.doc.reading li.steprow .step) {
    opacity: 1;
  }
  /* A paragraph step is a row too.
     A list item got a tinted row with an accent rule and a paragraph got nothing
     but a change of opacity — so a note written as prose showed a flicker as the
     dimming swapped and no mark of where you actually were. The step is the unit
     read mode walks whatever shape it takes, and it should look like one.

     The padding and the transparent border are on EVERY step, not just the
     current one, so the geometry never changes: only the colours do. The negative
     margin keeps the text's left edge exactly where it was, and the measure grows
     by the padding it just gained, or the line would rewrap on a doc that has no
     lists at all. */
  :global(.doc.reading > p),
  :global(.doc.reading > blockquote) {
    padding: 6px 12px;
    margin-left: -14px;
    max-width: calc(62ch + 26px);
    border-left: 2px solid transparent;
    border-radius: 8px;
    transition:
      opacity 0.25s var(--ease-in-out),
      background 0.25s var(--ease-in-out),
      border-color 0.25s var(--ease-in-out);
  }
  :global(.doc.reading > p.here),
  :global(.doc.reading > blockquote.here) {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
    border-left-color: var(--accent);
  }

  /* The current step, as a row. Covers both shapes: a tight list item is itself
     the step, a loose one only contains it. */
  :global(.doc.reading li.here) {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
    border-left-color: var(--accent);
  }
  :global(.doc.reading li.here::before) {
    color: var(--accent);
  }
  /* These two exist only to push the first step below the trigger line and give
     the last one room to reach it. Nothing should ever see them move, so
     animating a layout property here bought nothing and cost a reflow of the
     whole doc every time read mode was toggled. */
  .reading-lead,
  .reading-tail {
    flex: none;
    height: 0;
  }
</style>
