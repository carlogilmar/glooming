# lgtm — Implementation Plan

> A desktop tool for **reading code deeply**. Open one source file, get a parsed
> outline of it, and write an explanation next to it in extended markdown.
> Elixir first; the architecture assumes more languages later.

Status: **M0–M12 implemented**, then **superseded in shape** by the project model
(§10). Sections 1–9 are the original v1 plan — one file, one explanation — kept
as written because the parser, the reach diagram, focus, read mode and the motion
rules all still stand on that reasoning. Where they describe a doc *seeded* with
blocks, a snapshot of the code, or a reading as a set of files, §10 is what
replaced them; `CLAUDE.md` is the current map.

`src-tauri/tests/pipeline.rs` still asserts the parser matches `mockup/index.html`
line-for-line.

---

## 1. What this is

You open a code file. The window splits: **source on the left, your explanation
on the right**. lgtm parses the file, seeds the explanation with the module's
public and private functions, and you fill in the prose. Clicking a function in
the explanation focuses it in the source. The explanation is saved and comes
back next time.

That's the entire v1. It is a *reading* tool, not an editor and not a linter.

### Non-goals (deliberate, revisit later)

| Not doing | Why |
|---|---|
| Editing source code | lgtm reads. Your editor edits. |
| Git diffs, PR fetching, branch checkout | Cut in design. You read committed files; lgtm just opens a path. |
| Multi-file projects, call graphs, cross-module nav | v2 at the earliest. One file at a time. |
| Languages beyond Elixir | Python/JS come after the Elixir loop feels right. |
| Any AI/LLM involvement | The explanation is *yours*. That's the point of writing it. |

### Settled decisions

All confirmed before implementation started:

1. **The doc stores a snapshot of the source.** `docs.source` holds the file's
   text as read. A doc is a permanent *record of a reading* — prose can never
   silently drift onto code that changed underneath it.
2. **One module per file.** The Elixir community standard, so the seeder assumes
   it. `Outline` still returns a `Vec<ModuleInfo>` (the parser reports what it
   finds), but the UI seeds from the first module and shows a quiet notice if a
   file contains more. Multi-module handling is a later concern, not a v1 one.
3. **Reopening a path offers the existing doc** via a small chooser
   ("1 existing doc — branch `main`, 2 months ago"), so the library doesn't fill
   with near-duplicates.
4. **Doc title is seeded from the module name and is editable** afterwards.
5. **Branch is prefilled by reading `.git/HEAD`** — a plain file read, no git
   binary, no network. Missing `.git` → null, nothing breaks.
6. **Blame shells out to `git blame --line-porcelain`**, read-only and lazily on
   first press of the Blame button. The button is hidden when there's no `.git`.
   This is the only place git is invoked.

---

## 2. Stack

Same as Alexandria and Xray, matched version-for-version so nothing here is a
new thing to learn.

**Frontend** — SvelteKit 2 + Svelte 5 (runes), `adapter-static`, Vite 6,
Tailwind 4, TypeScript. `markdown-it` 14 for rendering, `highlight.js` 11
(core build, Elixir registered) for the code pane.

**Backend** — Tauri 2, Rust 2021. `sqlx` 0.8 (sqlite, macros, migrate),
`serde`, `thiserror`, `dirs`, `tokio`. Plugins: `tauri-plugin-dialog` (file
picker), `tauri-plugin-opener`, `tauri-plugin-clipboard-manager`.

**New to this project** — `tree-sitter` + `tree-sitter-elixir`. Pin exact
versions at implementation time; the Rust binding's API shifts between minors.

**Toolchain** — pinned with **asdf**, identical to Alexandria and Xray, so all
three projects share one installed toolchain. `.tool-versions` is committed at
the repo root:

```
rust 1.95.0
nodejs 25.9.0
pnpm 9.15.0
```

**pnpm is the only package manager.** No npm, no yarn — a stray `package-lock.json`
or `yarn.lock` should be treated as a bug.

```bash
# once per machine (plugins are shared across all three projects)
asdf plugin add rust && asdf plugin add nodejs && asdf plugin add pnpm
asdf install                 # reads .tool-versions

# setup
pnpm install                 # JS deps; cargo fetches Rust deps on first build

# develop — hot-reloading Svelte + Rust rebuilds
pnpm tauri dev

# checks
pnpm check                   # svelte-check
cargo check  --manifest-path src-tauri/Cargo.toml
cargo test   --manifest-path src-tauri/Cargo.toml   # the parser tests (M3, M9)
cargo clippy --manifest-path src-tauri/Cargo.toml

# ship a .app / .dmg
pnpm tauri build
```

`asdf install` must be run in the repo root before anything else — a mismatched
Node or Rust is the single most common way a Tauri build fails confusingly.

**Storage** — one SQLite file at
`~/Library/Application Support/com.alertmedia.lgtm/lgtm.db`, migrations in
`src-tauri/migrations/` run on startup via `sqlx::migrate!`, exactly as
`alexandria/src-tauri/src/db/mod.rs` does it.

### Layout

As built:

```
src/
  routes/+layout.svelte          theme init, global css
  routes/+page.svelte            app shell: titlebar, split, status bar, autosave
  lib/
    components/
      CodePane.svelte            source + line numbers + blame gutter + focus + hint pill
      DocPane.svelte             edit/preview toggle, block styling, row wiring
      Divider.svelte             draggable split, double-click reset
      Library.svelte             saved docs, search, delete
    stores/
      theme.svelte.ts            ported from Alexandria, default light
      focus.svelte.ts            which function is selected, shared by both panes
    markdownit.ts                markdown-it instance + the lgtm:functions fence renderer
    lgtmBlock.ts                 parsing the block body (mirrors reconcile.rs)
    ipc.ts                       typed wrappers over invoke()
  app.css                        design tokens for light and dark
src-tauri/
  src/
    commands/{mod,files,docs}.rs IPC surface (blame lives in files.rs)
    db/{mod,models,docs}.rs      pool, serde shapes, doc CRUD
    parse/{mod,elixir}.rs        tree-sitter → Outline
    seed.rs                      Outline → starter markdown
    reconcile.rs                 doc + re-parsed source → merged doc
    git.rs                       .git/HEAD read + lazy git blame
    error.rs  lib.rs  main.rs
  migrations/0001_initial.sql
  tests/pipeline.rs              end-to-end, pinned to the mockup
```

---

## 3. The core data flow

```
  ┌──────────┐   pick path    ┌─────────────┐
  │ Svelte   │───────────────▶│ Rust        │
  │ frontend │                │             │
  │          │◀───────────────│ read file   │──▶ source text + sha256
  │          │  OpenedFile    │ parse       │──▶ Outline (module + functions)
  │          │                │ query db    │──▶ existing docs for this path
  └────┬─────┘                └─────────────┘
       │
       │ no existing doc → seed markdown from Outline
       │ existing doc    → load its markdown + snapshot
       ▼
  render: markdown-it, with ```lgtm:functions rendered as the block component
       │
       │ you type ──▶ 800ms debounce ──▶ save_doc(id, markdown)
       ▼
  SQLite
```

Parsing happens **once per open** (and on explicit re-parse). It is not
incremental and does not need to be — tree-sitter on a 500-line file is
sub-millisecond, and nothing edits the source.

### The parse contract

Rust owns parsing; the frontend never sees a syntax tree. One serde struct
crosses the boundary:

```rust
pub struct Outline {
    pub lang: String,             // "elixir"
    pub modules: Vec<ModuleInfo>,
}
pub struct ModuleInfo {
    pub name: String,             // "MyApp.Accounts"
    pub line: u32,                // 1-based
    pub doc: Option<String>,      // @moduledoc text
    pub functions: Vec<FnInfo>,
}
pub struct FnInfo {
    pub name: String,             // "create_user"
    pub arity: u8,
    pub visibility: Visibility,   // Public | Private
    pub line: u32,                // first clause, 1-based
    pub end_line: u32,            // matching `end` (or same line if one-liner)
    pub clauses: u8,              // >1 for multi-clause functions
    pub doc: Option<String>,      // @doc text
}
```

`clauses` exists because of `normalize/1` in the mockup: Elixir routinely
defines one function across several clauses. The block shows **one row per
`name/arity`**, jumps to the first clause, and shows a `·2` badge when
`clauses > 1`.

**Elixir grammar note that will bite you:** `tree-sitter-elixir` has no
`function_definition` node. Everything is a `call` — `def foo(x) do … end` is a
call to the identifier `def` with a do-block argument. So the query is roughly:

```scheme
(call target: (identifier) @kw
      (arguments (call target: (identifier) @fn_name (arguments) @args))
      (do_block)? @body)
(#match? @kw "^(def|defp|defmacro|defmacrop)$")
```

with arity from counting `@args` children, and defaults (`\\`) meaning one
definition yields several arities — collapse those into a single row labelled
`f/1..2`. Budget real time for the query; it is the only genuinely fiddly part
of this project. Write it against fixture files with tests, not by eyeballing
the app.

---

## 4. The extended markdown block

One block type in v1: `lgtm:functions`.

````markdown
```lgtm:functions module=MyApp.Accounts
public:
  - create_user/1 : Entry point. Normalizes, validates, inserts.
  - get_user/1    : Plain fetch by id. Returns `nil` when missing.
  - get_user!/1   :
private:
  - normalize/1   : Trims and downcases the email.
  - changeset/2   : Cast + validate. The one place field rules live.
```
````

**Grammar** — deliberately forgiving, because you type it by hand:

- Info string: `lgtm:functions` plus optional `key=value` pairs.
- Body: `public:` / `private:` group headers; under each, `- name/arity : prose`.
- Everything after the **first** ` : ` is prose, and may contain colons,
  backticks, inline code. An empty explanation is legal and renders as the
  ghost "explain…" placeholder — that gap is the tool's nudge.
- Anything unparseable renders as a plain code fence rather than throwing. A
  malformed block must never lose your writing.

**Rendering** — a `md.renderer.rules.fence` override in `markdownit.ts`,
matching Alexandria's mermaid/cards approach: intercept the fence, build the
block's HTML by hand, emit rows carrying `data-line` so the click handler can
reach the code pane. Prose runs through `md.renderInline()` so backticks work.

The parsed shape is shared by the renderer and the reconciler:

```ts
type FnEntry = { name: string; arity: number; visibility: "public" | "private";
                 prose: string; line?: number; clauses?: number };
```

Adding `lgtm:callgraph`, `lgtm:flow`, etc. later means registering another
renderer against the same fence hook. That extensibility is the reason for the
`lgtm:` prefix.

---

## 5. Schema

```sql
-- 0001_initial.sql
CREATE TABLE docs (
  id          INTEGER PRIMARY KEY,
  path        TEXT NOT NULL,          -- absolute path as opened
  filename    TEXT NOT NULL,          -- denormalized for the library list
  lang        TEXT NOT NULL,          -- "elixir"
  title       TEXT NOT NULL,          -- module name, editable
  branch      TEXT,                   -- label, prefilled from .git/HEAD
  label       TEXT,                   -- free field: "PR #412", "claude-generated"
  markdown    TEXT NOT NULL,          -- the whole doc, extended syntax and all
  source      TEXT NOT NULL,          -- snapshot of the file when read
  source_sha  TEXT NOT NULL,          -- sha256 of `source`
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL
);
CREATE INDEX docs_path_idx       ON docs(path);
CREATE INDEX docs_updated_at_idx ON docs(updated_at DESC);
```

One table. No repos, no reviews, no git state. `branch` and `label` are inert
metadata — they exist so you can tell two readings of the same file apart.

**Branch prefill is a file read, not a git command.** Walk up from the file's
directory to the nearest `.git/`, read `HEAD`, take the text after
`ref: refs/heads/`. No git binary, no libgit2, no network. Missing `.git` →
`branch` is null and nothing breaks.

---

## 6. IPC surface

Every command returns `AppResult<T>` and is thin — logic lives in `db/` and
`parse/`, same as Alexandria.

| Command | In | Out |
|---|---|---|
| `open_file` | `path` | `OpenedFile { source, sha, outline, branch, existing: Vec<DocSummary> }` |
| `pick_file` | — | `Option<String>` (dialog plugin) |
| `create_doc` | `path, lang, title, branch, markdown, source, sha` | `Doc` |
| `save_doc` | `id, markdown, title?, branch?, label?` | `()` |
| `load_doc` | `id` | `Doc` |
| `list_docs` | `query?, limit` | `Vec<DocSummary>` |
| `delete_doc` | `id` | `()` |
| `reparse` | `path` | `Outline` + fresh `source`/`sha` |
| `blame_file` | `path` | `Vec<BlameLine { author, when, sha }>` (M10) |

`open_file` returning everything in one round trip is intentional: one invoke,
one render, no waterfall.

---

## 7. Milestones

Each is a working app and roughly one commit. Order is chosen so that something
runnable exists from M1 and every later milestone has something to demo on.

**M0 — Scaffold.** Commit `.tool-versions` (already present) and run
`asdf install`. `pnpm create tauri-app` (SvelteKit + TS), Tailwind 4, static
adapter, plugins wired, `pnpm check` / `cargo check` / `pnpm tauri dev` all
green. Bundle id `com.alertmedia.lgtm`. A README with the §2 commands.

**M1 — Read a file and show it.** `pick_file` + `open_file` (source only, no
parse). CodePane renders lines with numbers and hljs Elixir highlighting.
*Done when:* you can open any `.ex` and read it.

**M2 — The shell.** Titlebar, split layout, status bar, **theme store ported
from Alexandria** (light default, `.dark` on `<html>`, `light→dark→system`
cycle), **draggable divider** (20–80% clamp, double-click resets to 52%),
distinct doc-pane surface. This is `mockup/index.html`'s CSS becoming real
components. Cheap, and every later milestone is nicer to build against it.

**M3 — Parse Elixir.** `parse/elixir.rs`, the tree-sitter query, `Outline`.
Pure Rust, **unit-tested against fixture files** — multi-clause functions,
default args, one-line `do:`, nested modules, `defmacro`, a file with no module.
No UI yet. This is the milestone most likely to take twice as long as expected;
that's fine, it's the foundation.

**M4 — Database + seeding.** Migration, `db/`, doc CRUD. Opening a file with no
existing doc generates the seeded markdown from the `Outline` and inserts it.
Doc pane shows the raw markdown in a textarea. *Done when:* open a file, quit,
reopen, your text is still there.

**M5 — Render the block.** `markdownit.ts` + `lgtmBlock.ts` + the fence
renderer. Preview shows the styled public/private block from the mockup.
Edit/preview toggle.

**M6 — Autosave.** 800ms debounce, dirty dot in the pane header, `Saved ✓` in
the titlebar. Save on blur and on window close too.

**M7 — Linking and focus.** The interaction the whole tool exists for: click a
function → scroll + highlight through its matching `end`, one-shot flash, slow
2.1s breathing bar on the `def` line, **everything else dimmed to 32%**, doc row
pulses in sync with a nudging caret. Exit via **Esc / re-click the row / click
empty code / click the hint pill**, with the `Reading create_user/1 · esc to
exit` pill visible while focused. All four exits ship together — the mockup
proved one isn't enough.

**M8 — Polish pass.** Empty state before a file is open, error states
(unreadable file, parse failure, non-Elixir file), keyboard shortcuts
(`⌘O` open, `⌘S` force save, `⌘E` toggle edit/preview).

At M8 the mockup is fully real. Everything below is new ground.

**M9 — Staleness and reconcile.** Compare `source_sha` against the file on disk
when a doc is opened. If it changed: show a `code changed` marker with a
**Reconcile** action that re-parses and merges — prose kept keyed by
`name/arity`, new functions appended to their group, vanished ones struck
through rather than deleted. *Never silently discard writing.* Test this with
fixtures: added fn, removed fn, renamed fn, arity change.

**M10 — Blame gutter.** `git blame --line-porcelain <path>`, parsed in Rust,
**lazily on first press of the Blame button** — not on open. Author + relative
age printed only when the author changes, per-author color bar. Hide the button
when there's no `.git`. This is the one place git re-enters, read-only and
optional.

**M11 — Library.** A sidebar (or `⌘K` palette) listing saved docs by recency
with search over title/path/branch. Opening a path that already has docs shows
the chooser from §1. Without this, docs are unreachable after M6 and the tool
only works for one sitting.

**M12 — Export.** Copy a doc to the clipboard as plain markdown with the
`lgtm:functions` block flattened into a normal list — so it can be pasted into
a PR comment. Pairs with your existing `pr-description` skill.

### Then, and only then

Second block type (`lgtm:callgraph` or `lgtm:flow`), then a second language.
Python is the better second target than JS: tree-sitter-python is stable, and
`class`/`def`/`_private` maps cleanly onto the same `Outline` with no new
concepts. If the `Outline` struct survives Python unchanged, the abstraction
was right.

---

## 8. Risks

**The tree-sitter query is the whole project's load-bearing wall.** If M3 is
wrong, everything above it is wrong. Mitigation: fixtures and unit tests in
Rust, before any UI touches it.

**Seeded-doc churn.** If reconcile is annoying, you'll stop reopening docs and
lgtm becomes write-only. M9 deserves more care than its size suggests.

**Scope creep toward "a second editor."** The moment lgtm can edit source, it's
competing with your editor and loses. The left pane stays read-only.

**Prose keyed by `name/arity` breaks on rename.** A renamed function looks like
delete + add, and your explanation strands on the deleted one. Acceptable in
v1 (struck through, still readable, copy-pasteable). Fuzzy rename detection is
a v2 idea, not a v1 requirement.

---

## 9. Open questions

None blocking. `mockup/index.html` is committed on purpose — it is the visual
contract for M1–M8 and is referenced throughout this document.

---

## 10. Since then: the project is the unit (2026-11)

Using v1 for real — onboarding to codebases, not reviewing one change — moved the
centre of gravity from *a file* to *a project*. Inspired by Smalltalk, Glamorous
Toolkit and Lepiter: an environment you ask questions of, and a knowledge base of
notes beside it. What changed, and why, in the order it was decided:

| Was | Now | Why |
|---|---|---|
| Open a file; the doc is about it | Open a **project**; browse any file in it | onboarding is about a codebase, not a file |
| A reading = a set of files, each **snapshotted** | A **gloom** stores prose only; code is read live | a knowledge base about live code should show its decay (struck-through references), not freeze the code and drift silently |
| Seeded with `lgtm:*` blocks | No blocks; the **Woop** shows live views beside the note | a block's values were text, correct only while a snapshot guaranteed them |
| Line references (`L25-29`) | Lines *inside a function* (`Mod.fun/2:3-6`) | they follow code that moves, and say when they break |
| Bare names resolved by thread | Every reference names its module | a bare `enabled?/2` says nothing about which file it is in |
| Library modal, file strip, origin file | The **Hub**: topics in reading order, Recent | a knowledge base needs a table of contents, and a reading order for the next person |
| One column, then a split | **Woop \| Gloom**, one at a time (`⌘1`/`⌘2`/`⌘J`) | each half of a split was too short to do its job |
| Import with a branch check | (export/import being redesigned) | there is no snapshot left to validate |
| `▷ Read`, then `▷ LGTM` | `▷ Gloom` / `▶ Glooming` | *to gloom* is to read a codebase this way |
| Every module gets the same views | **Behaviour views**: a `use Broadway` module adds its wiring and lifecycle | a module that implements a behaviour is best read through what that behaviour is — the first of a family (GenServer, Oban next) |
| Woop \| Gloom, a switch in the right pane | **Places**: the Hub (⌘1), the file's Woop (⌘2) — over an open gloom as a sheet — and the gloom (⌘3); a gloom starts from a selection | exploring and explaining are two activities, not two views of one thing; the Woop belongs to the file (`mockup/flow.html`) |
| A gloom is prose | A gloom is **text or a diagram**, chosen when it is named | some understanding is a shape before it is a sentence; a canvas of live references, explored by clicking, is the same idea as a chip in prose |

Schema: `0004` dropped `doc_files` and the snapshot columns and gave glooms a
`project_id`; `0005` added `topics` and a gloom's `topic_id` / `position`;
`0006` added a gloom's `kind` and its `diagram` (the canvas, as JSON). A
project index (`index.rs`, a `defmodule` line scan) maps every module to its file,
so a reference resolves across the codebase and read mode can walk into files
nobody opened. The details, and everything that was built and then cut, are in
`CLAUDE.md`.

## 11. Diagram glooms (2026-12)

`mockup/diagrams.html` is the contract; `CLAUDE.md` (*Diagram glooms*) has the
detail. The short version of the reasoning:

- **A second type, not a block in the note.** A fenced diagram syntax was
  considered and declined: it would spend the pane on a text format nobody wants
  to type, and it would reopen the cut `lgtm:*` blocks. A diagram gloom gives
  the whole Gloom side to a canvas.
- **Nodes are references; nothing else is.** A node is the same text a chip is —
  `MyApp.Billing`, `…charge`, `…charge/2`, `…charge/2:3-6` — resolved live by
  the same resolver, struck through when gone. Lines and their labels are plain
  drawing and words. A first cut checked each line against the code's real calls
  and drew it solid or dashed; it needed explaining, so it went.
- **Explored, not walked.** No read mode: clicking a node selects its code, as
  clicking a chip does. Lines flow on focus only.
- **Stored as JSON beside the prose**, in `docs.diagram`. It holds references,
  your words and positions — never code — so "a gloom stores your words and
  nothing else" still holds, with positions the one thing that is not words.
- **One opinion about health.** The Hub, the file loader and search read a
  diagram through `diagramProse`, its nodes written out as references, so the
  note's renderer and resolver judge both kinds. A second resolver would be a
  second opinion.
- **The type is cheap to get wrong.** Last-used preselected; switchable while the
  gloom is empty, enforced in the backend (`set_doc_kind`, `is_untouched`).
- **Svelte Flow** (`@xyflow/svelte`) for the canvas — dragging, connecting,
  zoom, selection and resizing are not where this tool's ideas are.

## 12. Gloom-lang: ask your codebase (2026-12)

`mockup/ask.html` is the contract — open it, it computes every answer from a
dummy project with a few regexes standing in for tree-sitter. This section is the
plan it was built from; `CLAUDE.md` (*Gloom-lang*) describes it as built.

**Built (2026-12), Q0–Q8 in one pass.** Where the build departed from the plan:
test files are left out of the model (an answer about the design, not the test
suite); a capture (`&Mod.fun/2`, `&fun/1`) is followed as a use rather than
counted as unfollowed; calls through `import` are not counted as unfollowed (a
bare call cannot be told from a local one, and counting every `is_nil` would be
noise); `run_query` reports `pending` while the project is being read, and the
section reruns on the model's generation, so nobody presses ▶ twice.

### Why

Glamorous Toolkit's argument is that developers read code because reading handles
any context, but slowly and inaccurately — and that a tool built for the question
is fast and accurate. The Woop already answers fixed questions about one file. A
gloom-lang query is the step after: **the reader asks**, across the whole project,
and the answer is code you can click. A gloom stores the question, never the
answer, so a gloom becomes a live explanation of the design: `expect_none()`
turns a question into a claim about the design that says the day the code stops
keeping it.

### The language

```
query   := source ( "|>" step )*
source  := Module | Module.fun | Module.fun/arity | functions() | modules()
step    := name "(" arg? ")"
arg     := "depth:" N  |  Part.Of.App  |  "text with * wildcards"
```

Whitespace and newlines are free; one step per line reads well. Names resolve as
references in prose do — the full name, or the shortest unique dot-suffix — with
**the project's own modules first** (`Repo` is `MyApp.Repo`, not the `Ecto.Repo`
it uses). Completion always writes the full name.

Every value has a **kind**, and every step takes kinds and gives one — which is
what makes completion after `|>` offer only what fits, and what makes the errors
specific:

| Step | Takes | Gives | Asks |
|---|---|---|---|
| `called_by(depth: N)` | function / module, functions, modules | call sites | who calls it; `depth` follows callers' callers (default 1, max 6) |
| `calls(depth: N)` | function / module, functions | call sites | what it calls |
| `used_by()` | a module | modules | what `use`s it or declares it `@behaviour` |
| `within(Part)` | sites, modules, functions | the same | only inside a namespace (`MyAppWeb`, `MyApp.Workers`) |
| `named("pat")` | modules, functions | the same | by name; `*` is the wildcard |
| `modules()` | sites, functions | modules | the modules they are in, with a count |
| `functions()` | sites, modules | functions | the functions they are in |
| `expect_none()` | sites, modules, functions | a verdict | a claim: this should find nothing |

`called_by` was `callers` in the mockup for a while: beside `calls` the two
differed by two letters and read as one thing. Now each reads as a sentence with
its subject on the left, and `called_by` matches `used_by`.

**Not in v1, on purpose:** unused-code queries (static analysis cannot see
`apply/3` or dynamic dispatch, so it would call live code dead); domain views
(routes, schema fields, queues — each needs its own parser, and comes after the
core proves itself, the way the Broadway Woop did); set operations, sorting,
`expect_some`. Wait for real glooms to ask for them.

### The model: every file, parsed in the background

The index stays names only. Beside it, a **project model**: every `.ex`/`.exs`
parsed with tree-sitter, in memory, per project.

- **Measured** with the real parser, release build, one thread: `ams_pipeline`,
  383 files / 78,005 lines, **0.34 s**; `auth_service`, 255 / 28,892, 0.13 s —
  about 4.4 µs a line. Split across cores, a million-line app is under a second.
- **Opening never waits.** The project lands on its Hub as now; the build starts
  at the same moment on a blocking thread, split into chunks over
  `std::thread::available_parallelism()` with `std::thread::scope` (no new
  dependency). The code pane, the Woop and references are untouched — they parse
  the one file on screen, as today. **Only queries wait.**
- **Fresh on focus, incrementally.** The window regaining focus already re-reads
  loaded files and rebuilds the index (`returned` in `+page.svelte`). It also
  asks the model to refresh: stat every file (mtime + size — milliseconds for
  hundreds), re-parse only what changed, drop what is gone, add what is new, and
  rebuild the call index from the per-file facts. A branch switch is a bigger
  batch on the same path.
- **A generation counter.** Each build or refresh bumps it; a result carrying an
  old generation is discarded, so two quick focus events never leave answers
  computed from a mix of versions.
- **No disk cache, no re-parse button, no file watcher — yet.** A disk cache at
  0.34 s would mostly invent a staleness problem (the index's own argument).
  Freshness is the tool's job, not the user's. A watcher (`notify`, debounced)
  is the answer if Glooming-on-a-second-monitor turns out to matter; focus is
  the loop people actually use. Revisit the cache if a real project passes ~2 s.

**What the parser must add.** `ModuleInfo.deps` records only *aliased* modules'
calls, deliberately — the reach diagram is about declared dependencies. Queries
need every call, so each module gains, beside it and `#[serde(skip)]` (the file
outline sent to the frontend does not grow):

- `calls: Vec<Call>` — `{ caller: Option<name/arity>, module, fun, arity, line }`,
  for remote calls with aliases resolved (`alias A.{B, C}`, `as:`), full names
  (`Ecto.Changeset.change`), `__MODULE__`, and local calls to the module's own
  functions; `|>` adds one to the arity (the existing `call_arity` rule).
- `uses: Vec<Use>` — `{ module, line, how: Use | Behaviour }` for `use X` and
  `@behaviour X`.
- `unfollowed: u32` — calls it saw and cannot resolve: `apply/3`, `mod.fun()`
  on a variable, `&Mod.fun/2` captures, calls through `import`. Answers report
  the count ("1 dynamic call not followed"), because a missing caller must never
  read as proof that there is none — the reach diagram's `import` rule again.

Files that fail to read (binary, >2 MB) or parse only partly are counted, and an
answer says so ("1 file could only be partly read").

### Where it runs: Rust

Queries run **next to the model**, in Rust, so outlines never cross the IPC
boundary. The frontend gets names for completion and answers to draw.

| Command | Does |
|---|---|
| `model_build(path)` | start a build; emits `model://progress {done, total, generation}`, then `model://ready {files, lines, ms, generation}` |
| `model_refresh(path)` | the incremental refresh; emits `model://changed {reread: [paths], generation}` |
| `analyze_query(path, text, cursor)` | the editor's every keystroke: token spans with their state (name resolved / unknown / ambiguous, step known / unknown), the kind flowing at the cursor, and completions for it |
| `run_query(path, text)` | the answer: the final kind, its items (with `hop` for depth), a verdict for claims, `unfollowed` / partly-read counts, or a positioned error |

One grammar, one kind table, one resolver — in Rust. The mockup kept them in JS
and the help card, the completion and the errors had to agree by hand.

New code: `src-tauri/src/model/` (the per-file store, build, refresh, call
index), `src-tauri/src/query/` (`lang.rs` tokens and parse with spans,
`eval.rs` the steps, `complete.rs`), `src-tauri/src/commands/query.rs` (thin).
`AppState` gains the model behind a lock, keyed by project path.

### The UI

- **The band says it is reading** — `Reading the project · 212 of 383 files`, then
  `383 files · read`, fading — but only if the build takes longer than ~300 ms; a
  flash of status on a small project is noise. A refresh says `re-read 3 files`
  the same way. No modal, no blocking spinner: a tool opened fifty times a day
  must not hold you at the door. A `model` store (`src/lib/stores/model.svelte.ts`)
  listens to the events.
- **A query section** (`QueryCell.svelte`): ▶, the editor, `?`, `×`; under it one
  line — the count, `● live` or `edited — ▶ to run`, and List / Graph — then the
  answer. The editor is a textarea over a highlighted mirror (the `/` menu's
  mirror trick): names as badges, steps in the query hue (`--ask`, a new token —
  cyan, `--syn-at`'s hue), unknowns with an amber wavy underline. Completion
  opens under the caret (the editor is monospace, so a column is a width).
  `⌘↵` runs; an edited query dims its old answer until it runs again.
- **Stored as a fence**: ` ```query ` with the query inside, ` ```query graph `
  for the graph form. `markdownit.ts` renders the fence as a mount point; the pane
  mounts a `QueryCell` into each after render. Mind *a sole `{@html}` owns its
  parent's children*: the mount points live inside the rendered HTML and are
  re-mounted after every render, never inserted beside it.
- **`+ Query`** in the rendered note: hovering the gap between two blocks offers
  it, and one sits at the end. Blocks carry their source line (markdown-it's
  `map`), so the insert lands in the markdown at the right line. Editing a query
  in place rewrites its fence, as the ambiguity chooser rewrites a reference.
- **The answer**:
  - *List* — one row per result, what it is then where (`MyApp.Checkout.complete/1
    — checkout.ex:7`). A `depth:` answer is a **tree**, each function under the
    one it leads to, a chain that comes back on itself marked *loops back*.
  - *Graph* — **the Woop's reach diagram, asked a question**: boundaries with
    their functions inside, only the lines that pierce them, the right column
    ordered by barycentre, app / library / stdlib inks. `called_by()` is every
    calling module reaching the one thing; `calls()` is exactly the Woop's
    picture of one function. A `depth:` answer unrolls into one column per hop,
    calls always left to right. Hover traces; **a click pins**, and every path
    through the pinned function keeps flowing while you read the code it opened
    — click it again, or empty space, to let go.
  - Anything clicked opens in the code pane, as a reference does.
  - There is no table: it said what the list says.
- **Live**: every query that is not mid-edit reruns on `model://ready` and
  `model://changed`. New rows ring once; a pin survives if its function does; a
  claim that breaks turns its section amber.
- **Reading mode walks the prose only.** Every query section collapses to its one
  line while `▷ Gloom` runs and opens again, untouched, when it stops. A query is
  clicked, not read: walking into each answer — tried in the mockup, a deep one in
  execution order — turned interactive data into a slideshow. The editor's
  highlighted names are not `code.ref`, so the walk does not see them.
- **`?`** on a query: every step with what it takes and gives, the ones that fit
  at the caret lit, and a link to the **Gloom-lang guide** — eight recipes, a
  question beside the query that answers it, and nothing else. A longer guide was
  written and cut: too much to read; the recipes were what got used.
- **Diagram glooms: no queries in v1.** A query node on a canvas is a later idea.

### Milestones

Each ends with `cargo test`, `cargo clippy`, `pnpm check` and the three audits
clean, and a hand-off saying what to look at.

| | Build | Done when |
|---|---|---|
| **Q0** | Fixture — done: `src-tauri/tests/fixtures/shop/` is the mockup's dummy project, file for file; `shop_changed/` holds the two "code change" toggles (overlay it on `shop`) | — |
| **Q1** | Parser facts: `calls`, `uses`, `unfollowed` on `ModuleInfo`, `#[serde(skip)]` | unit tests per shape: alias forms, `__MODULE__`, pipe arity, local calls, `use` / `@behaviour`, each unfollowed form; the wire format unchanged (`the_wire_format_is_camel_case`) |
| **Q2** | `model/`: parallel build, incremental refresh, generation, events; `model_build` / `model_refresh` | builds `shop`; a refresh after overlaying `shop_changed` re-reads exactly 3 files; a deleted file leaves the model; a stale generation is dropped |
| **Q3** | `query/`: tokens, parse with spans, kinds, the eight steps, `depth`, errors; `analyze_query` / `run_query` | **every row of the table below**, as a Rust test |
| **Q4** | Frontend `model` store; band status; build in `enterProject`, refresh in `returned` | open a project: Hub at once, status only if slow; edit a file in your editor, come back: `re-read 1 file` |
| **Q5** | `QueryCell`: fence, mount, editor + mirror, analyze-driven badges and completion, ▶ / `⌘↵`, List and tree, `+ Query`, `×`, edit-in-place rewriting the fence | a query typed with completion alone; the stored markdown is the fence and nothing else |
| **Q6** | Graph: reach and chain renderers (`src/lib/queryGraph.ts`), hover trace, pin | the `called_by`, `calls`, `depth`, `used_by` and `modules()` pictures match the mockup |
| **Q7** | Liveness and reading: rerun on model events, ring, pin retention, edited dim; collapse in read mode; `?` card and the recipes guide; `--ask` in both themes and read mode | `shop` → overlay `shop_changed` → focus: the claim flips to ✓ and `Refunds.recharge/1` rings in |
| **Q8** | `CLAUDE.md`: a *Gloom-lang* section (what is here, as built); mockup list; motion audit for the trace, ring and pin | — |

### The answers, pinned

From the mockup, against `fixtures/shop` (and `shop` + `shop_changed` where
said). Q3 makes each a test. Sites are written `caller @ file:line`.

| Query | Answer |
|---|---|
| `MyApp.Billing.charge/2 \|> called_by()` | `Checkout.complete/1 @ checkout.ex:7`, `Subscriptions.Renewal.renew/1 @ renewal.ex:8`, `Workers.RetryCharge.perform/1 @ retry_charge.ex:10`, `MyAppWeb.InvoiceController.pay/2 @ invoice_controller.ex:9` |
| `MyApp.Billing.charge/2 \|> called_by(depth: 3)` | the four above, then hop 2: `Scheduler.renew_due/1 @ scheduler.ex:7`, `MyAppWeb.CheckoutController.create/2 @ checkout_controller.ex:6`; hop 3: `Workers.RenewalCron.perform/1 @ renewal_cron.ex:7` |
| `MyApp.Checkout.complete/1 \|> calls()` | `Orders.invoice_for/1 @ :5`, `Billing.charge/2 @ :7`, `Orders.mark_complete/2 @ :8` |
| `MyApp.Workers.RenewalCron.perform/1 \|> calls(depth: 3)` | `Scheduler.renew_due/1`, `DateTime.utc_now/0`; hop 2: `Repo.all/1`, `Scheduler.due_query/1`, `Enum.each/2`, `Renewal.renew/1`; hop 3: `Ecto.Query.where/3`, `Plan.next_invoice/1`, `Billing.charge/2` |
| `Oban.Worker \|> used_by()` | `Workers.RenewalCron`, `Workers.RetryCharge`, `Workers.SendReceipt` — all `use` |
| `MyApp.PaymentProvider \|> used_by()` | `MyApp.Gateway` — `@behaviour` |
| `modules() \|> within(MyApp.Workers)` | `RenewalCron`, `RetryCharge`, `SendReceipt` |
| `functions() \|> named("mark_*")` | `Billing.mark_paid/2`, `Orders.mark_complete/2` |
| `MyApp.Repo \|> called_by() \|> modules()` | `Billing` ×1, `Orders` ×2, `Subscriptions.Scheduler` ×1, `Workers.RetryCharge` ×1, `MyAppWeb.InvoiceController` ×1 |
| `MyApp.Repo \|> called_by() \|> functions()` | `Billing.mark_paid/2`, `Orders.invoice_for/1`, `Orders.mark_complete/2`, `Scheduler.renew_due/1`, `RetryCharge.perform/1`, `InvoiceController.pay/2` |
| `MyApp.Repo \|> called_by() \|> within(MyAppWeb) \|> expect_none()` | ✗ broken — `InvoiceController.pay/2 @ invoice_controller.ex:7` |
| the same, `shop` + `shop_changed` | ✓ holds |
| `MyApp.Billing.charge/2 \|> called_by()`, `shop` + `shop_changed` | the four, plus `Admin.Refunds.recharge/1 @ refunds.ex:6` |
| `MyApp.Billing.charge/2 \|> used_by()` | error — *used_by() takes a module — here it gets a function* |
| `MyApp.Billing.charge/2 \|> callers()` | error — *No step callers() — did you mean called_by()?* |
| `Biling.charge \|> called_by()` | error — *No module Biling in this project* |
| `… \|> called_by() \|> named("x")` | error — *named() takes modules or functions — here it gets call sites* |
| `… \|> called_by(depth: x)` | error — *called_by() takes nothing, or depth: 3* |

### Open questions

- **The Hub and claims.** A broken `expect_none()` is the strongest signal a gloom
  can carry; showing it as the Hub's `⚠` is likely right, and needs the Hub to run
  queries (it renders notes already, through `factsOf`).
- **Queries in diagram glooms** — a node whose content is an answer.
- **A watcher**, if the second-monitor case is real.
- **Export** — the fence travels as text and resolves on any checkout of the same
  repository; nothing extra is needed, but it is worth saying when export returns.

### Stage one (2026-12)

Built from `mockup/ask-stage1.html`: `unit_tests`, `untested`,
`only_called_inside`, `largest`, `cycles`, `outside`, `signals`, callbacks in
`used_by`, module-level answers, namespaces as a starting point, and one rule
for what every step about functions takes. Each answer is pinned in
`query/tests.rs` against `shop` and its overlays. `CLAUDE.md` (*Gloom-lang*) has
the detail. Left for later, deliberately: Phoenix (routes, `entry_points`),
Ecto (schemas, associations), Oban (`enqueued_by`), and reading
`Telemetry.Metrics` definitions — each a slice through the parser, the Woop and
the language together.

