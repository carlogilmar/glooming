<div align="center">

<img src="app-icon.png" alt="Glooming" width="140" />

# Glooming

</div>

A desktop tool for reading an Elixir codebase deeply. Open a project, browse its
modules beside live views of what each one is and touches, and write what you
work out as **glooms** — notes whose references walk the code in the order your
prose takes it. Nothing is copied out of your code, and nothing is ever written
into it.

https://github.com/user-attachments/assets/9dfaab9c-31c2-4264-83b2-e253fd9d5cbb

## Platform

Glooming is built and tested on **macOS only**. Tauri can build it for Windows
and Linux, but nobody has run it there yet, so expect rough edges. The
shortcuts in this README are the Mac ones and use `⌘`. The code also accepts
`Ctrl` wherever it checks for `⌘`, so `Ctrl+K` should open the Hub on Windows,
but nobody has tried it. Some combinations may also be taken by Windows itself.

## Requirements

| Tool | Version | Why |
|---|---|---|
| [asdf](https://asdf-vm.com) | any | pins the toolchain via `.tool-versions` |
| Rust | 1.95.0 | Tauri backend, tree-sitter parsing |
| Node.js | 25.9.0 | frontend build |
| pnpm | 9.15.0 | **the only package manager** — a `package-lock.json` is a bug |
| Xcode Command Line Tools | — | macOS only; `xcode-select --install` |

## Getting started

```bash
git clone <repo-url> glooming
cd glooming

# Install the pinned toolchain. Plugins are one-time per machine.
asdf plugin add rust && asdf plugin add nodejs && asdf plugin add pnpm
asdf install

pnpm install          # JS deps; cargo fetches Rust deps on first build
pnpm tauri dev        # run the app
```

The first `pnpm tauri dev` compiles the Rust side from scratch — a few minutes.

> **`Port 1420 is already in use`** means an orphaned Vite server survived a
> previous run: `lsof -ti:1420 | xargs kill -9`

## Using it

**Open a project.** Home lists the folders you have opened. *Open a folder…*
adds one; any Elixir project works, and nothing in it is ever modified.

**You land on the Hub** (`⌘1`), the project's table of contents: every gloom,
arranged in topics you drag them into. A new project has none yet, and offers
the two ways in — explore the code, or start explaining it.

**Woop the code.** Open a file with `⌘T` (type part of its name or path), the
file tree (`⌘B`), or a reference. The window splits: the source on the left,
read-only and always live from disk; on the right the file's **Woop**: its
moduledoc, its surface (every function, public and private) and its reach (the
modules it calls, drawn as lines leaving the module). Click a function to select
it in the code, and `esc` to let go. Following a call opens the next module;
`⌘[` and `⌘]` walk back and forward along the way you came.

**Gloom what you find.** `⌘N` starts a gloom: name it after the question you are
answering, then write. Select code and the pill offers *Write about this* or
*Draw this*, which starts one from that selection. In a gloom:

| Write | It becomes |
|---|---|
| `` `MyApp.Billing` `` | a reference to the module — click to open it |
| `` `MyApp.Billing.charge` `` / `` `MyApp.Billing.charge/2` `` | a function, every arity or one |
| `` `MyApp.Billing.charge/2:3-6` `` | lines 3–6 of that function, counted from its `def` |
| `/` while editing | a menu of the module on screen and its functions |
| `+ Woop` | a query section (below) |
| `+ Diagram` | a canvas of references you place and connect |

A reference always names its full module, finds its function wherever it moves,
and strikes itself through when the function is gone. `⌘E` switches between
editing and preview; `⌘2` lays the file's Woop over the gloom and `⌘3` brings
the gloom back. **`▷ Gloom`** (`⌘R`) walks the code in the order your prose
names it: scroll the note and the code pane follows, across files.

`?` lists the keys.

## Asking questions: Gloom-lang

A query asks the whole project something and answers with code you can click.
In a gloom, press `+ Woop`, type a query, and run it with `▶` or `⌘R`. The
gloom stores the question, never the answer, so it is recomputed against the
code every time.

A query is a **thing**, then **steps**, joined with Elixir's pipe:

```elixir
MyApp.Billing.charge/2 |> called_by(depth: 3)
```

The thing can be a function (`MyApp.Billing.charge/2`, or without the arity for
every one), a module (`MyApp.Billing`), or a namespace (`MyApp`: everything under
it). Each step takes what flows into it and hands on something else, so
completion after `|>` offers only the steps that fit, and an error says which
step did not and why. `?` beside the editor lists them all.

The answer shows as a **list**, a **tree** for `depth:` answers, or a **graph**.
Clicking a row opens its code and copies its full name, ready for the next
query. A graph zooms (`−` / `+`, pinch or ⌘-scroll), fits, and `⤢ Open` shows it
over the whole window.

### The steps

| Step | Answers | Example |
|---|---|---|
| `called_by(depth: N)` | every call into it; `depth` follows the callers' callers. A module in gives the modules calling it | `MyApp.Billing.charge/2 \|> called_by(depth: 3)` |
| `reaches(depth: N)` | everything it calls, in this module and others | `MyApp.Checkout.complete/1 \|> reaches()` |
| `used_by()` | modules that `use` it or declare it as `@behaviour`, with their callbacks | `Oban.Worker \|> used_by()` |
| `functions(named:)` | a module's functions, or the functions call sites are in | `MyApp.Billing \|> functions(named: "mark_*")` |
| `modules(named:)` | everything under a namespace, or the modules call sites lead to | `MyApp.Subscriptions \|> modules()` |
| `unit_tests(depth: N)` | the tests that call it, through a setup or helper too | `MyApp.Billing.charge/2 \|> unit_tests(depth: 2)` |
| `untested()` | public functions no test calls | `MyApp.Billing \|> untested()` |
| `only_called_inside()` | public functions nothing outside their module calls: could be private | `MyApp.Billing \|> only_called_inside()` |
| `largest(n)` | the longest functions, every clause counted (5 by default) | `MyApp \|> largest(10)` |
| `cycles()` | modules that call each other in a loop, and every call making it | `MyApp \|> cycles()` |
| `signals(depth: N)` | a flow's steps and what each records in production (metric, log, trace), and where it is blind | `MyApp.Workers.RenewalCron.perform/1 \|> signals(depth: 4)` |
| `within(Part)` | keeps only what is inside one part of the app | `MyApp.Repo \|> called_by() \|> within(MyAppWeb)` |
| `outside(Part)` | keeps only what crosses out of it | `MyApp.Subscriptions \|> reaches() \|> outside(MyApp.Subscriptions)` |
| `expect_none()` | a claim: this should find nothing. It shows ✓ Holds, or ✗ Broken with what it found | `MyApp \|> cycles() \|> expect_none()` |

Two can start a query on their own, searching the whole project by name:

```elixir
functions(named: "handle_*")
modules(named: "*Controller")
```

### Questions worth asking

| Question | Query |
|---|---|
| Who calls this, and from where? | `MyApp.Billing.charge/2 \|> called_by(depth: 2)` |
| What does this flow touch? | `MyApp.Checkout.complete/1 \|> reaches(depth: 3)` |
| Does the web layer go straight to the database? | `MyApp.Repo \|> called_by() \|> within(MyAppWeb) \|> expect_none()` |
| What does this part depend on outside itself? | `MyApp.Accounts \|> reaches() \|> outside(MyApp.Accounts)` |
| Which tests cover this? | `MyApp.Billing.charge/2 \|> unit_tests()` |
| What would production show for this job? | `MyApp.Workers.RenewalCron.perform/1 \|> signals(depth: 4)` |
| Are there loops between modules? | `MyApp \|> cycles()` |

**What it cannot see.** Answers come from reading the code, not running it.
Calls through `import`, `apply/3` or a module held in a variable are not
followed, and an answer says how many unfollowed calls the project has: a
missing caller is never proof there is none. Tests are read apart, so
`called_by()` answers about the app, not the suite.

`CLAUDE.md` is the map of how it all fits together.
