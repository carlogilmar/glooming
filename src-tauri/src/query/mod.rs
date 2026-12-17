//! Gloom-lang: a question about the project, answered from the model.
//!
//! `mockup/ask.html` is the contract and `IMPLEMENTATION_PLAN.md` §12 the
//! reasoning. A query is a thing, then steps, joined by Elixir's pipe:
//!
//! ```text
//! MyApp.Repo |> called_by() |> within(MyAppWeb) |> expect_none()
//! ```
//!
//! Every value has a [`Kind`], and every step takes kinds and gives one — which
//! is what lets completion offer only the steps that fit, and what makes an
//! error say *which* step did not fit and why. The grammar, the step table and
//! the resolver live here and nowhere else: the editor's badges, its completion,
//! the `?` card and the answers all come from this module.

pub mod complete;

use crate::model::{FileEntry, FnLite, ProjectModel};
use std::collections::HashMap;
use crate::parse::{elixir, ModuleInfo, UseHow};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

// ------------------------------------------------------------------ kinds ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Fnref,
    Modref,
    Sites,
    Modules,
    Functions,
    Verdict,
    /// Tests, by file and describe — `unit_tests()`.
    Tests,
    /// Loops of calls between modules — `cycles()`.
    Cycles,
    /// A flow's steps, each with what it records — `signals()`.
    Steps,
}

impl Kind {
    /// The phrase errors and completion use.
    pub fn words(self) -> &'static str {
        match self {
            Kind::Fnref => "a function",
            Kind::Modref => "a module",
            Kind::Sites => "call sites",
            Kind::Modules => "modules",
            Kind::Functions => "functions",
            Kind::Verdict => "a verdict",
            Kind::Tests => "tests",
            Kind::Cycles => "cycles",
            Kind::Steps => "a flow's steps",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Kind::Fnref => "function",
            Kind::Modref => "module",
            Kind::Sites => "sites",
            Kind::Modules => "modules",
            Kind::Functions => "functions",
            Kind::Verdict => "✓/✗",
            Kind::Tests => "tests",
            Kind::Cycles => "cycles",
            Kind::Steps => "steps",
        }
    }
}

/// What a step accepts. `Ref` is a single module or function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    Ref,
    Modref,
    Sites,
    Modules,
    Functions,
    Tests,
    Cycles,
}

impl Takes {
    fn fits(self, k: Kind) -> bool {
        matches!(
            (self, k),
            (Takes::Ref, Kind::Fnref | Kind::Modref)
                | (Takes::Modref, Kind::Modref)
                | (Takes::Sites, Kind::Sites)
                | (Takes::Modules, Kind::Modules)
                | (Takes::Functions, Kind::Functions)
                | (Takes::Tests, Kind::Tests)
                | (Takes::Cycles, Kind::Cycles)
        )
    }
    fn words(self) -> &'static str {
        match self {
            Takes::Ref => "a module or a function",
            Takes::Modref => "a module",
            Takes::Sites => "call sites",
            Takes::Modules => "modules",
            Takes::Functions => "functions",
            Takes::Tests => "tests",
            Takes::Cycles => "cycles",
        }
    }
    fn short(self) -> &'static str {
        match self {
            Takes::Ref => "ref",
            Takes::Modref => "module",
            Takes::Sites => "sites",
            Takes::Modules => "modules",
            Takes::Functions => "functions",
            Takes::Tests => "tests",
            Takes::Cycles => "cycles",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gives {
    Same,
    Kind(Kind),
}

pub struct Step {
    pub name: &'static str,
    pub takes: &'static [Takes],
    pub gives: Gives,
    pub doc: &'static str,
    pub ex: &'static str,
    /// The argument as the card shows it.
    pub arg: Option<&'static str>,
    /// The argument may be left out — `called_by()` is `called_by(depth: 1)`.
    pub optional: bool,
}

impl Step {
    pub fn fits(&self, k: Kind) -> bool {
        self.takes.iter().any(|t| t.fits(k))
    }
    pub fn gives_for(&self, k: Kind) -> Kind {
        match self.gives {
            Gives::Same => k,
            Gives::Kind(g) => g,
        }
    }
}

/// What names functions, for every step about functions: one function, a
/// module (its functions), a namespace (every function under it — it arrives as
/// modules), or a set an earlier step found. `|> functions()` is never needed
/// just to get there.
const FNS: &[Takes] = &[Takes::Ref, Takes::Modules, Takes::Functions];

pub const STEPS: &[Step] = &[
    Step { name: "called_by", takes: &[Takes::Ref, Takes::Functions, Takes::Modules], gives: Gives::Kind(Kind::Sites),
        doc: "every call into it — depth: N follows the callers' callers; a module in, the modules calling it out", ex: "MyApp.Billing.charge/2 |> called_by(depth: 3)", arg: Some("depth: N"), optional: true },
    // `reaches`, not `calls`: beside `called_by` the two read as one thing, and
    // "reach" is already the Woop's word for exactly this picture. Not
    // `internal_calls` — the answer goes out to other modules too. `calls` is
    // gone, not aliased: one name per thing.
    Step { name: "reaches", takes: &[Takes::Ref, Takes::Functions, Takes::Modules], gives: Gives::Kind(Kind::Sites),
        doc: "everything it calls, here and in other modules — the Woop's reach; depth: N keeps going", ex: "MyApp.Checkout.complete/1 |> reaches()", arg: Some("depth: N"), optional: true },
    Step { name: "used_by", takes: &[Takes::Modref], gives: Gives::Kind(Kind::Modules),
        doc: "modules that `use` it or declare it as @behaviour — with each one's callbacks, when they are known", ex: "Oban.Worker |> used_by()", arg: None, optional: false },
    Step { name: "functions", takes: &[Takes::Modref, Takes::Sites, Takes::Modules], gives: Gives::Kind(Kind::Functions),
        doc: "a module's functions, public and private — or the functions call sites are in; named: filters", ex: "MyApp.Billing |> functions(named: \"mark_*\")", arg: Some("named: \"…\""), optional: true },
    Step { name: "modules", takes: &[Takes::Modref, Takes::Sites, Takes::Functions, Takes::Modules], gives: Gives::Kind(Kind::Modules),
        doc: "everything under a module or namespace — or the modules call sites lead to; named: filters", ex: "MyApp.Subscriptions |> modules()", arg: Some("named: \"…\""), optional: true },
    Step { name: "unit_tests", takes: FNS, gives: Gives::Kind(Kind::Tests),
        doc: "the tests that call it — through a setup or a helper too; depth: N adds tests reaching it through others", ex: "MyApp.Billing.charge/2 |> unit_tests(depth: 2)", arg: Some("depth: N"), optional: true },
    Step { name: "untested", takes: FNS, gives: Gives::Kind(Kind::Functions),
        doc: "public functions no test calls", ex: "MyApp.Billing |> untested()", arg: None, optional: false },
    Step { name: "only_called_inside", takes: FNS, gives: Gives::Kind(Kind::Functions),
        doc: "public functions nothing outside their module calls — candidates to make private", ex: "MyApp.Billing |> only_called_inside()", arg: None, optional: false },
    Step { name: "largest", takes: FNS, gives: Gives::Kind(Kind::Functions),
        doc: "the longest functions, every clause counted (5 unless you say)", ex: "MyApp |> largest(5)", arg: Some("n"), optional: true },
    Step { name: "cycles", takes: &[Takes::Modref, Takes::Modules], gives: Gives::Kind(Kind::Cycles),
        doc: "modules that call each other in a loop", ex: "MyApp |> cycles()", arg: None, optional: false },
    Step { name: "signals", takes: &[Takes::Ref, Takes::Functions], gives: Gives::Kind(Kind::Steps),
        doc: "a flow's steps and what each records in production — metrics, logs, traces — and where it is blind; depth: N", ex: "MyApp.Workers.RenewalCron.perform/1 |> signals(depth: 4)", arg: Some("depth: N"), optional: true },
    Step { name: "within", takes: &[Takes::Sites, Takes::Modules, Takes::Functions, Takes::Tests], gives: Gives::Same,
        doc: "only what is inside one part of the app (a call: its far end)", ex: "… |> within(MyAppWeb)", arg: Some("part"), optional: false },
    Step { name: "outside", takes: &[Takes::Sites, Takes::Modules, Takes::Functions, Takes::Tests], gives: Gives::Same,
        doc: "only what lies outside one part of the app — what crosses its boundary", ex: "MyApp.Subscriptions |> reaches() |> outside(MyApp.Subscriptions)", arg: Some("part"), optional: false },
    Step { name: "expect_none", takes: &[Takes::Sites, Takes::Modules, Takes::Functions, Takes::Tests, Takes::Cycles], gives: Gives::Kind(Kind::Verdict),
        doc: "a claim: this should find nothing", ex: "MyApp |> cycles() |> expect_none()", arg: None, optional: false },
];

pub struct Source {
    pub name: &'static str,
    pub gives: Kind,
    pub doc: &'static str,
    pub ex: &'static str,
}

pub const SOURCES: &[Source] = &[
    Source { name: "functions", gives: Kind::Functions, doc: "functions anywhere in the project, by name", ex: "functions(named: \"handle_*\")" },
    Source { name: "modules", gives: Kind::Modules, doc: "modules anywhere in the project, by name", ex: "modules(named: \"*Controller\")" },
];

pub fn step(name: &str) -> Option<&'static Step> {
    STEPS.iter().find(|s| s.name == name)
}

/// `named: "handle_*"` — the option `functions(…)` and `modules(…)` take, as
/// sources and as steps. It was a step of its own (`|> named(…)`), which read as
/// one more thing to do where it is a narrowing of the one being done.
fn named_of(arg: &str, name: &str) -> Result<Option<String>, String> {
    if arg.is_empty() {
        return Ok(None);
    }
    arg.strip_prefix("named:")
        .map(str::trim)
        .and_then(|a| a.strip_prefix('"'))
        .and_then(|a| a.strip_suffix('"'))
        .map(|p| Some(p.to_string()))
        .ok_or_else(|| format!("`{name}()` takes nothing, or `named: \"handle_*\"`."))
}

fn fn_item(m: &ProjectModel, module: &str, f: &FnLite) -> Option<Item> {
    fn_item_with(m, module, f, None)
}

fn fn_item_with(m: &ProjectModel, module: &str, f: &FnLite, detail: Option<String>) -> Option<Item> {
    let (file, _) = m.module(module)?;
    Some(Item::Fn(FnItem {
        module: module.to_string(),
        path: file.path.clone(),
        rel: file.rel.clone(),
        name: f.name.clone(),
        arity: f.arity,
        line: f.line,
        end: f.end,
        private: f.private,
        size: f.size,
        clauses: f.clauses,
        detail,
    }))
}

pub fn source(name: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.name == name)
}

/// The `?` card and the guide, from the one table.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepDoc {
    pub name: &'static str,
    pub takes: Vec<&'static str>,
    pub gives: &'static str,
    pub doc: &'static str,
    pub ex: &'static str,
    pub arg: Option<&'static str>,
    pub optional: bool,
    pub source: bool,
}

pub fn docs() -> Vec<StepDoc> {
    SOURCES
        .iter()
        .map(|s| StepDoc { name: s.name, takes: vec![], gives: s.gives.short(), doc: s.doc, ex: s.ex, arg: None, optional: false, source: true })
        .chain(STEPS.iter().map(|s| StepDoc {
            name: s.name,
            takes: s.takes.iter().map(|t| t.short()).collect(),
            gives: match s.gives {
                Gives::Same => "same",
                Gives::Kind(k) => k.short(),
            },
            doc: s.doc,
            ex: s.ex,
            arg: s.arg,
            optional: s.optional,
            source: false,
        }))
        .collect()
}

// ----------------------------------------------------------------- answers ---

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FnAt {
    pub name: String,
    pub arity: u8,
    pub line: u32,
    pub end: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub module: String,
    pub fun: String,
    pub arity: u8,
    pub in_project: bool,
    /// `app`, `lib` or `std` — the graph's ink.
    pub ink: &'static str,
    /// Where the called function is, when the project defines it — so the graph
    /// can open what a line points at, not only where it starts.
    pub path: Option<String>,
    pub line: Option<u32>,
    pub end: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub module: String,
    pub path: String,
    pub rel: String,
    /// The line of the call.
    pub line: u32,
    /// The function the call is written in.
    pub caller: Option<FnAt>,
    /// Or the macro it is written in, outside any function:
    /// `actions › create :settle › change`.
    pub at: Option<String>,
    pub target: Target,
    /// From `reaches()`: the interesting end is the target, not the caller.
    pub out: bool,
    pub hop: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModItem {
    pub module: String,
    pub path: String,
    pub rel: String,
    pub line: u32,
    pub how: Option<UseHow>,
    pub count: Option<u32>,
    /// `used_by()` of a behaviour the project defines: each of its callbacks,
    /// and whether this module defines it.
    pub callbacks: Option<Vec<CallbackMark>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallbackMark {
    pub name: String,
    pub arity: u8,
    /// Where this module defines it; `None` when it is missing.
    pub line: Option<u32>,
    /// Where the behaviour declares it — what a missing one opens.
    pub declared: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestItem {
    /// The test module.
    pub module: String,
    pub path: String,
    pub rel: String,
    pub describe: Option<String>,
    pub name: String,
    pub line: u32,
    pub end: u32,
    /// 1 when the test calls it; more when it reaches it through other functions.
    pub hop: u8,
    /// For a test that reaches it through another function: that function.
    pub via: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleItem {
    /// The loop in order; the first is repeated at the end only in the reading.
    pub modules: Vec<String>,
    /// Every call making each link of the loop, link by link in the loop's
    /// order, in source order within a link.
    pub calls: Vec<Site>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    /// `metric`, `log` or `trace`.
    pub kind: &'static str,
    /// A log's level.
    pub level: Option<String>,
    /// What it says: the event's name, the message, the span's name — as written.
    /// Through a helper that exists to record it, the helper's name.
    pub text: String,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepItem {
    pub module: String,
    pub path: String,
    pub rel: String,
    pub name: String,
    pub arity: u8,
    pub line: u32,
    pub end: u32,
    /// 1 for where the flow starts.
    pub hop: u8,
    /// The step that calls this one (`Module.fun/arity`).
    pub parent: Option<String>,
    /// `visible`, `quiet` or `blind`.
    pub verdict: &'static str,
    pub signals: Vec<Signal>,
    /// What it calls outside the app — why a silent step is blind.
    pub outside: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FnItem {
    pub module: String,
    pub path: String,
    pub rel: String,
    pub name: String,
    pub arity: u8,
    pub line: u32,
    pub end: u32,
    pub private: bool,
    /// Lines, every clause counted.
    pub size: u32,
    pub clauses: u8,
    /// A word on why it is here — `called by charge/2` for `only_called_inside()`.
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Item {
    Site(Site),
    Module(ModItem),
    Fn(FnItem),
    Test(TestItem),
    Cycle(CycleItem),
    Step(StepItem),
}

impl Item {
    fn module(&self) -> &str {
        match self {
            Item::Site(s) => &s.module,
            Item::Module(m) => &m.module,
            Item::Fn(f) => &f.module,
            Item::Test(t) => &t.module,
            Item::Cycle(c) => c.modules.first().map_or("", String::as_str),
            Item::Step(s) => &s.module,
        }
    }

    /// The end that matters for `within()` / `outside()`: a call's far end — who
    /// calls, for `called_by()`; what is called, for `reaches()`.
    fn far(&self) -> &str {
        match self {
            Item::Site(s) if s.out => &s.target.module,
            other => other.module(),
        }
    }
}

/// What the query started from, when it named one thing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    pub module: String,
    pub fun: Option<String>,
    pub arity: Option<u8>,
    pub in_project: bool,
    pub ink: &'static str,
    pub path: Option<String>,
    /// The function's lines, when the origin is one function the project defines.
    pub line: Option<u32>,
    pub end: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QError {
    pub message: String,
    /// The offending part of the query, in UTF-16 units (the editor's).
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    /// `ok`, `error`, or `pending` — the project is still being read.
    pub status: &'static str,
    pub kind: Option<Kind>,
    pub items: Vec<Item>,
    /// A claim's verdict.
    pub holds: Option<bool>,
    pub depth: u8,
    pub origin: Option<Origin>,
    /// How to show each module the answer names.
    pub labels: BTreeMap<String, String>,
    /// Calls in the project nobody can follow statically, files only partly read,
    /// files not read — so an empty answer never reads as proof.
    pub unfollowed: u32,
    pub partial: u32,
    pub skipped: u32,
    pub error: Option<QError>,
    pub generation: u64,
    /// `module` when a module went into `called_by()` / `reaches()`: the answer
    /// is read at module level — the modules on the other end, with counts.
    pub level: Option<&'static str>,
    /// For `untested()`: how many public functions were asked about.
    pub total: Option<u32>,
    /// How a list of functions is read, when the last step decides it:
    /// `ranked` (largest), `untested`, `inside` (only_called_inside).
    pub shape: Option<&'static str>,
}

impl Answer {
    pub fn pending() -> Self {
        Answer { status: "pending", ..Default::default() }
    }
}

// ------------------------------------------------------------------ parsing ---

/// `MyApp.Billing`, `MyApp.Billing.charge`, `MyApp.Billing.charge/2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefSpec {
    pub module: String,
    pub fun: Option<String>,
    pub arity: Option<u8>,
}

/// Split as written, before anything is resolved. `None` when it is not a name.
pub fn split_ref(text: &str) -> Option<(String, Option<String>, Option<u8>)> {
    let (body, arity) = match text.rsplit_once('/') {
        Some((b, a)) => (b, Some(a.parse::<u8>().ok()?)),
        None => (text, None),
    };
    let parts: Vec<&str> = body.split('.').collect();
    let is_mod = |p: &str| p.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && p.chars().all(|c| c.is_alphanumeric() || c == '_');
    let is_fun = |p: &str| {
        p == "*"
            || (p.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
                && p.trim_end_matches(['!', '?']).chars().all(|c| c.is_alphanumeric() || c == '_'))
    };
    let last = *parts.last()?;
    if parts.len() >= 2 && is_fun(last) {
        let module = &parts[..parts.len() - 1];
        if !module.iter().all(|p| is_mod(p)) {
            return None;
        }
        let fun = (last != "*").then(|| last.to_string());
        return Some((module.join("."), fun, arity));
    }
    if arity.is_some() || !parts.iter().all(|p| is_mod(p)) {
        return None;
    }
    Some((body.to_string(), None, None))
}

/// Resolve a module as written: the full name, or the shortest unique dot-suffix
/// — **the project's own modules first**: `Repo` is `MyApp.Repo`, not the
/// `Ecto.Repo` it uses. A name reaches outside only when nothing inside answers.
pub fn resolve_module(m: &ProjectModel, text: &str) -> Result<String, String> {
    if m.in_project(text) || m.externals.contains(text) {
        return Ok(text.to_string());
    }
    let suffix = format!(".{text}");
    let mut mine: Vec<&String> = m.by_module.keys().filter(|n| n.ends_with(&suffix)).collect();
    if mine.is_empty() {
        mine = m.externals.iter().filter(|n| n.ends_with(&suffix)).collect();
    }
    mine.sort();
    match mine.len() {
        1 => Ok(mine[0].clone()),
        0 => Err(format!("No module `{text}` in this project, or called by it.")),
        n => Err(format!(
            "`{text}` names {n} modules — {}. Write more of the name.",
            mine.iter().map(|s| format!("`{s}`")).collect::<Vec<_>>().join(", ")
        )),
    }
}

pub fn resolve_ref(m: &ProjectModel, text: &str) -> Result<RefSpec, String> {
    let Some((module, fun, arity)) = split_ref(text) else {
        return Err(format!("`{text}` is not a name — write `Module`, `Module.fun` or `Module.fun/2`."));
    };
    Ok(RefSpec { module: resolve_module(m, &module)?, fun, arity })
}

/// A part of the app — a namespace like `MyApp.Workers`, which need not be a
/// module itself.
pub fn resolve_scope(m: &ProjectModel, text: &str) -> Result<String, String> {
    if m.namespaces.contains(text) {
        return Ok(text.to_string());
    }
    let suffix = format!(".{text}");
    let hits: Vec<&String> = m.namespaces.iter().filter(|n| n.ends_with(&suffix)).collect();
    match hits.len() {
        1 => Ok(hits[0].clone()),
        0 => Err(format!("Nothing in this project lives under `{text}`.")),
        _ => Err(format!(
            "`{text}` names several parts of the app — {}.",
            hits.iter().map(|s| format!("`{s}`")).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The query's segments between pipes, with their byte offsets. A `|>` inside a
/// string is text.
pub fn split_pipe(text: &str) -> Vec<(usize, &str)> {
    let mut parts = Vec::new();
    let (mut start, mut in_str) = (0, false);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_str = !in_str,
            b'|' if !in_str && bytes.get(i + 1) == Some(&b'>') => {
                parts.push((start, &text[start..i]));
                start = i + 2;
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push((start, &text[start..]));
    parts
}

/// `name(args)` — a step or a whole-project source.
pub fn split_call(seg: &str) -> Option<(&str, &str)> {
    let t = seg.trim();
    let open = t.find('(')?;
    let name = t[..open].trim_end();
    if !t.ends_with(')') || name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit()) {
        return None;
    }
    Some((name, t[open + 1..t.len() - 1].trim()))
}

pub fn utf16_at(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].encode_utf16().count()
}

pub fn byte_at(text: &str, utf16: usize) -> usize {
    let mut n = 0;
    for (b, c) in text.char_indices() {
        if n >= utf16 {
            return b;
        }
        n += c.len_utf16();
    }
    text.len()
}

/// The kind flowing at the end of `text`, without running anything — what
/// completion after `|>` offers for. `None` when it cannot tell.
pub fn kind_of(m: &ProjectModel, text: &str) -> Option<Kind> {
    let parts = split_pipe(text);
    let src = parts[0].1.trim();
    let mut kind = match split_call(src) {
        Some((name, _)) => source(name)?.gives,
        None => match resolve_ref(m, src) {
            Ok(r) if r.fun.is_none() && namespace(m, src).is_some() => Kind::Modules,
            Ok(r) if r.fun.is_some() => Kind::Fnref,
            Ok(_) => Kind::Modref,
            Err(_) => {
                namespace(m, src)?;
                Kind::Modules
            }
        },
    };
    for (_, seg) in &parts[1..] {
        let (name, _) = split_call(seg)?;
        let s = step(name)?;
        if !s.fits(kind) {
            return None;
        }
        kind = s.gives_for(kind);
    }
    Some(kind)
}

// --------------------------------------------------------------------- run ---

enum Val {
    One(RefSpec),
    Many(Kind, Vec<Item>),
    Verdict(bool, Vec<Item>),
}

impl Val {
    fn kind(&self) -> Kind {
        match self {
            Val::One(r) if r.fun.is_some() => Kind::Fnref,
            Val::One(_) => Kind::Modref,
            Val::Many(k, _) => *k,
            Val::Verdict(..) => Kind::Verdict,
        }
    }
}

fn ink(m: &ProjectModel, module: &str) -> &'static str {
    if m.in_project(module) {
        "app"
    } else if elixir::is_stdlib(module) {
        "std"
    } else {
        "lib"
    }
}

fn fn_at(fns: Option<&Vec<FnLite>>, sig: &str) -> Option<FnAt> {
    let (name, arity) = sig.rsplit_once('/')?;
    let arity: u8 = arity.parse().ok()?;
    let f = fns?.iter().find(|f| f.name == name && f.arity == arity)?;
    Some(FnAt { name: f.name.clone(), arity: f.arity, line: f.line, end: f.end })
}

fn glob(pattern: &str, name: &str) -> bool {
    // `*` matches any run; everything else is literal.
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let mut rest = name;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(p) else { return false };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(p);
        } else if let Some(at) = rest.find(p) {
            rest = &rest[at + p.len()..];
        } else {
            return false;
        }
    }
    true
}

fn depth_of(arg: &str, name: &str) -> Result<u8, String> {
    if arg.is_empty() {
        return Ok(1);
    }
    let n = arg
        .strip_prefix("depth:")
        .and_then(|d| d.trim().parse::<u8>().ok())
        .filter(|&d| d >= 1)
        .ok_or_else(|| format!("`{name}()` takes nothing, or `depth: 3` — how many hops to follow."))?;
    Ok(n.min(6))
}

fn in_scope(module: &str, scope: &str) -> bool {
    module == scope || module.strip_prefix(scope).is_some_and(|r| r.starts_with('.'))
}

/// Every module/function a value stands for, as references.
fn refs_of(v: &Val) -> Vec<RefSpec> {
    match v {
        Val::One(r) => vec![r.clone()],
        Val::Many(_, items) => items
            .iter()
            .map(|i| match i {
                Item::Fn(f) => RefSpec { module: f.module.clone(), fun: Some(f.name.clone()), arity: Some(f.arity) },
                other => RefSpec { module: other.module().to_string(), fun: None, arity: None },
            })
            .collect(),
        Val::Verdict(..) => vec![],
    }
}

fn site(m: &ProjectModel, f: &FileEntry, module: &ModuleInfo, c: &crate::parse::Call, out: bool, hop: u8) -> Site {
    let arity = m.canonical_arity(&c.module, &c.fun, c.arity);
    Site {
        module: module.name.clone(),
        path: f.path.clone(),
        rel: f.rel.clone(),
        line: c.line,
        caller: fn_at(m.fns.get(&module.name), &c.caller),
        at: c.at.clone(),
        target: {
            let at = m.module(&c.module).and_then(|(tf, tm)| {
                // A module named, not called: it opens at its `defmodule`.
                if c.fun.is_empty() {
                    return Some((tf.path.clone(), tm.line, tm.line));
                }
                let f = m.fns.get(&c.module)?.iter().find(|x| x.name == c.fun && x.arity == arity)?;
                Some((tf.path.clone(), f.line, f.end))
            });
            Target {
                module: c.module.clone(),
                fun: c.fun.clone(),
                arity,
                in_project: m.in_project(&c.module),
                ink: ink(m, &c.module),
                path: at.as_ref().map(|a| a.0.clone()),
                line: at.as_ref().map(|a| a.1),
                end: at.as_ref().map(|a| a.2),
            }
        },
        out,
        hop,
    }
}

fn called_by(m: &ProjectModel, from: &Val, depth: u8) -> Vec<Item> {
    // Breadth first, one hop at a time: the callers of the callers. A function is
    // visited once, so a cycle ends instead of looping.
    let mut refs = refs_of(from);
    let mut visited: HashSet<String> =
        refs.iter().map(|r| format!("{}.{}/{}", r.module, r.fun.as_deref().unwrap_or(""), r.arity.unwrap_or(0))).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for hop in 1..=depth {
        if refs.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for f in &m.files {
            for module in &f.modules {
                for c in &module.calls {
                    let arity = m.canonical_arity(&c.module, &c.fun, c.arity);
                    let hit = refs.iter().any(|r| {
                        c.module == r.module
                            && r.fun.as_ref().is_none_or(|fun| *fun == c.fun)
                            && r.arity.is_none_or(|a| a == arity)
                            // A module's own calls into itself are not its callers.
                            && !(r.fun.is_none() && module.name == r.module)
                    });
                    if !hit || !seen.insert(format!("{}:{}:{}", module.name, c.line, c.fun)) {
                        continue;
                    }
                    out.push(Item::Site(site(m, f, module, c, false, hop)));
                    // Written in a macro, not a function: nothing calls it in turn.
                    if c.at.is_some() {
                        continue;
                    }
                    let (name, a) = c.caller.rsplit_once('/').unwrap_or((&c.caller, "0"));
                    let id = format!("{}.{}/{}", module.name, name, a);
                    if visited.insert(id) {
                        next.push(RefSpec { module: module.name.clone(), fun: Some(name.to_string()), arity: a.parse().ok() });
                    }
                }
            }
        }
        refs = next;
    }
    out
}

fn calls(m: &ProjectModel, from: &Val, depth: u8) -> Result<Vec<Item>, String> {
    let mut refs = refs_of(from);
    let mut visited: HashSet<String> =
        refs.iter().map(|r| format!("{}.{}/{}", r.module, r.fun.as_deref().unwrap_or(""), r.arity.unwrap_or(0))).collect();
    let mut out = Vec::new();
    for hop in 1..=depth {
        if refs.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for r in &refs {
            let Some((f, module)) = m.module(&r.module) else {
                if hop == 1 {
                    return Err(format!("`{}` is not in this project, so its code cannot be read.", r.module));
                }
                continue;
            };
            for c in &module.calls {
                let (name, a) = c.caller.rsplit_once('/').unwrap_or((&c.caller, "0"));
                let mine = r.fun.as_ref().is_none_or(|fun| fun == name) && r.arity.is_none_or(|ar| a.parse() == Ok(ar));
                if !mine {
                    continue;
                }
                let s = site(m, f, module, c, true, hop);
                let id = format!("{}.{}/{}", s.target.module, s.target.fun, s.target.arity);
                let defined = m.fns.get(&s.target.module).is_some_and(|fs| fs.iter().any(|x| x.name == s.target.fun && x.arity == s.target.arity));
                if defined && visited.insert(id) {
                    next.push(RefSpec { module: s.target.module.clone(), fun: Some(s.target.fun.clone()), arity: Some(s.target.arity) });
                }
                out.push(Item::Site(s));
            }
        }
        refs = next;
    }
    Ok(out)
}

// ---- the rule, and the namespaces it lets in --------------------------------

/// A name that is only a namespace — `MyApp`, with no module of its own. The
/// project's own namespace wins over an outside module of the same name:
/// `MyAppWeb` is the web layer's modules, though `use MyAppWeb, :controller`
/// also names a (macro) module `MyAppWeb`.
pub fn namespace(m: &ProjectModel, text: &str) -> Option<String> {
    if m.in_project(text) {
        return None;
    }
    if m.namespaces.contains(text) {
        return Some(text.to_string());
    }
    if m.externals.contains(text) {
        return None;
    }
    resolve_scope(m, text).ok()
}

fn mod_item(f: &FileEntry, mi: &ModuleInfo) -> Item {
    Item::Module(ModItem { module: mi.name.clone(), path: f.path.clone(), rel: f.rel.clone(), line: mi.line, how: None, count: None, callbacks: None })
}

/// Every module under a name — and the module itself, when it is one.
fn modules_under(m: &ProjectModel, name: &str) -> Vec<Item> {
    let prefix = format!("{name}.");
    m.modules().filter(|(_, mi)| mi.name == name || mi.name.starts_with(&prefix)).map(|(f, mi)| mod_item(f, mi)).collect()
}

/// The functions a value names, by the one rule for every step about
/// functions: a function, a module's functions, every function of a set of
/// modules (a namespace arrives as one), or a set an earlier step found.
fn fns_of(m: &ProjectModel, v: &Val) -> Result<Vec<(String, FnLite)>, String> {
    Ok(match v {
        Val::One(r) => {
            let fs = m.fns.get(&r.module).ok_or_else(|| format!("`{}` is not in this project, so its functions cannot be read.", r.module))?;
            fs.iter()
                .filter(|f| r.fun.as_ref().is_none_or(|n| *n == f.name) && r.arity.is_none_or(|a| a == f.arity))
                .map(|f| (r.module.clone(), f.clone()))
                .collect()
        }
        Val::Many(Kind::Modules, items) => items
            .iter()
            .flat_map(|i| {
                let md = i.module().to_string();
                m.fns.get(&md).into_iter().flatten().map(move |f| (md.clone(), f.clone()))
            })
            .collect(),
        Val::Many(Kind::Functions, items) => items
            .iter()
            .filter_map(|i| match i {
                Item::Fn(fi) => m.fns.get(&fi.module)?.iter().find(|f| f.name == fi.name && f.arity == fi.arity).map(|f| (fi.module.clone(), f.clone())),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    })
}

fn fid(module: &str, name: &str, arity: u8) -> String {
    format!("{module}.{name}/{arity}")
}

/// What a call targets, as a function's identity.
fn target_id(m: &ProjectModel, c: &crate::parse::Call) -> String {
    fid(&c.module, &c.fun, m.canonical_arity(&c.module, &c.fun, c.arity))
}

// ---- tests ------------------------------------------------------------------

/// The tests that call these functions — hop 1 — and, with `depth`, the tests
/// that call a function that calls them, hop by hop.
fn unit_tests(m: &ProjectModel, targets: &[(String, FnLite)], depth: u8) -> Vec<Item> {
    let mut level: HashMap<String, u8> = targets.iter().map(|(md, f)| (fid(md, &f.name, f.arity), 1)).collect();
    let mut frontier: HashSet<String> = level.keys().cloned().collect();
    for hop in 2..=depth {
        let mut next = HashSet::new();
        for (_, module) in m.modules() {
            for c in &module.calls {
                if frontier.contains(&target_id(m, c)) {
                    let caller = format!("{}.{}", module.name, c.caller);
                    if !level.contains_key(&caller) {
                        level.insert(caller.clone(), hop);
                        next.insert(caller);
                    }
                }
            }
        }
        frontier = next;
    }
    let mut out = Vec::new();
    for (f, t) in m.all_tests() {
        let best = t
            .calls
            .iter()
            .filter_map(|c| {
                let id = target_id(m, c);
                level.get(&id).map(|h| (*h, id))
            })
            .min_by_key(|(h, _)| *h);
        if let Some((hop, id)) = best {
            out.push(Item::Test(TestItem {
                module: t.module.clone(),
                path: f.path.clone(),
                rel: f.rel.clone(),
                describe: t.describe.clone(),
                name: t.name.clone(),
                line: t.line,
                end: t.end,
                hop,
                via: (hop > 1).then_some(id),
            }));
        }
    }
    out
}

// ---- cycles -----------------------------------------------------------------

/// Loops of calls among a set of modules: each strongly connected group of two
/// or more, read as one loop through it — the shortest from its first module
/// back to itself — with the call that makes each link.
fn cycles(m: &ProjectModel, names: &[String]) -> Vec<Item> {
    let idx: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let n = names.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    // Every call making each link, not only the first: the loop is broken by
    // removing all of one link's calls, so how many there are is the finding.
    let mut link: HashMap<(usize, usize), Vec<Site>> = HashMap::new();
    for (a, name) in names.iter().enumerate() {
        let Some((f, module)) = m.module(name) else { continue };
        // A call from a macro is not a function's, and a loop of modules naming
        // each other there (`belongs_to` one way, `has_many` back) is the
        // design of the data, not calls going round.
        for c in module.calls.iter().filter(|c| c.at.is_none()) {
            let Some(&b) = idx.get(c.module.as_str()) else { continue };
            if a == b {
                continue;
            }
            let calls = link.entry((a, b)).or_default();
            if calls.is_empty() {
                adj[a].push(b);
            }
            calls.push(site(m, f, module, c, true, 1));
        }
    }
    // Tarjan, iterative enough for a project's modules.
    struct T { index: Vec<Option<usize>>, low: Vec<usize>, on: Vec<bool>, stack: Vec<usize>, next: usize, sccs: Vec<Vec<usize>> }
    fn strong(v: usize, adj: &[Vec<usize>], t: &mut T) {
        t.index[v] = Some(t.next);
        t.low[v] = t.next;
        t.next += 1;
        t.stack.push(v);
        t.on[v] = true;
        for &w in &adj[v] {
            if t.index[w].is_none() {
                strong(w, adj, t);
                t.low[v] = t.low[v].min(t.low[w]);
            } else if t.on[w] {
                t.low[v] = t.low[v].min(t.index[w].unwrap_or(usize::MAX));
            }
        }
        if Some(t.low[v]) == t.index[v] {
            let mut scc = Vec::new();
            while let Some(w) = t.stack.pop() {
                t.on[w] = false;
                scc.push(w);
                if w == v {
                    break;
                }
            }
            t.sccs.push(scc);
        }
    }
    let mut t = T { index: vec![None; n], low: vec![0; n], on: vec![false; n], stack: Vec::new(), next: 0, sccs: Vec::new() };
    for v in 0..n {
        if t.index[v].is_none() {
            strong(v, &adj, &mut t);
        }
    }
    let mut out = Vec::new();
    for scc in t.sccs.into_iter().filter(|s| s.len() > 1) {
        let inside: HashSet<usize> = scc.iter().copied().collect();
        let start = *scc.iter().min_by_key(|&&v| &names[v]).expect("non-empty");
        // Shortest way round, breadth first, from `start` back to it.
        let mut prev: HashMap<usize, usize> = HashMap::new();
        let mut queue = std::collections::VecDeque::from([start]);
        let mut back = None;
        while let Some(v) = queue.pop_front() {
            for &w in &adj[v] {
                if !inside.contains(&w) {
                    continue;
                }
                if w == start {
                    back = Some(v);
                    break;
                }
                if let std::collections::hash_map::Entry::Vacant(e) = prev.entry(w) {
                    e.insert(v);
                    queue.push_back(w);
                }
            }
            if back.is_some() {
                break;
            }
        }
        let Some(last) = back else { continue };
        let mut path = vec![last];
        while let Some(&p) = prev.get(path.last().expect("non-empty")) {
            path.push(p);
        }
        if *path.last().expect("non-empty") != start {
            path.push(start);
        }
        path.reverse();
        let calls = path
            .iter()
            .enumerate()
            .flat_map(|(i, &a)| link.get(&(a, path[(i + 1) % path.len()])).cloned().unwrap_or_default())
            .collect();
        out.push(Item::Cycle(CycleItem { modules: path.iter().map(|&v| names[v].clone()).collect(), calls }));
    }
    out.sort_by(|a, b| a.module().cmp(b.module()));
    out
}

// ---- signals ----------------------------------------------------------------

const LOG_LEVELS: [&str; 9] = ["debug", "info", "notice", "warning", "warn", "error", "critical", "alert", "emergency"];

/// A call that says something in production: a telemetry event (a metric), a
/// log, a span (a trace). `None` for every other call.
fn signal_of(c: &crate::parse::Call) -> Option<Signal> {
    let text = c.arg.clone().unwrap_or_default();
    match c.module.as_str() {
        ":telemetry" if matches!(c.fun.as_str(), "execute" | "span") => Some(Signal { kind: "metric", level: None, text, line: c.line }),
        "Logger" if LOG_LEVELS.contains(&c.fun.as_str()) => Some(Signal { kind: "log", level: Some(if c.fun == "warn" { "warning".into() } else { c.fun.clone() }), text, line: c.line }),
        "Logger" if c.fun == "log" => Some(Signal { kind: "log", level: None, text, line: c.line }),
        md if md.ends_with("Tracer") && matches!(c.fun.as_str(), "with_span" | "start_span" | "span") => Some(Signal { kind: "trace", level: None, text, line: c.line }),
        _ => None,
    }
}

type Recorded = Option<(&'static str, Option<String>, String)>;

/// A function that exists to record something, and does nothing else: every
/// call it makes is a signal, the standard library, or another such function —
/// `Analytics.message_count/1` → `execute/4` → `:telemetry.execute`. Its caller
/// is the one recording; read as a step of its own, the caller showed as
/// *quiet* beside a metric it is in fact sending. What it records, or `None`.
fn records_only(m: &ProjectModel, module: &str, f: &FnLite, depth: u8, memo: &mut HashMap<String, Recorded>) -> Recorded {
    let id = fid(module, &f.name, f.arity);
    if let Some(r) = memo.get(&id) {
        return r.clone();
    }
    // Not yet known reads as "no" — a loop of helpers is not a wrapper.
    memo.insert(id.clone(), None);
    let (_, mi) = m.module(module)?;
    let sig = format!("{}/{}", f.name, f.arity);
    let mut found: Recorded = None;
    for c in mi.calls.iter().filter(|c| c.caller == sig) {
        if let Some(s) = signal_of(c) {
            found = found.or(Some((s.kind, s.level, s.text)));
            continue;
        }
        if elixir::is_stdlib(&c.module) || c.module.starts_with(':') {
            continue;
        }
        let ar = m.canonical_arity(&c.module, &c.fun, c.arity);
        let inner = match m.fns.get(&c.module).and_then(|fs| fs.iter().find(|x| x.name == c.fun && x.arity == ar)) {
            Some(callee) if depth > 0 => records_only(m, &c.module, callee, depth - 1, memo),
            _ => None,
        };
        match inner {
            Some(r) => found = found.or(Some(r)),
            None => return None,
        }
    }
    memo.insert(id, found.clone());
    found
}

/// Walk a flow from where it starts, in the order the code calls, and say for
/// each step what it records — and, for one that records nothing, whether it
/// calls outside the app, which is where production is blind.
fn signals(m: &ProjectModel, starts: &[(String, FnLite)], depth: u8) -> Vec<Item> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut memo = HashMap::new();
    #[allow(clippy::too_many_arguments)]
    fn visit(
        m: &ProjectModel,
        module: &str,
        f: &FnLite,
        hop: u8,
        parent: Option<String>,
        depth: u8,
        seen: &mut HashSet<String>,
        memo: &mut HashMap<String, Recorded>,
        out: &mut Vec<Item>,
    ) {
        let id = fid(module, &f.name, f.arity);
        if !seen.insert(id.clone()) {
            return;
        }
        let Some((file, mi)) = m.module(module) else { return };
        let sig = format!("{}/{}", f.name, f.arity);
        let mut calls: Vec<&crate::parse::Call> = mi.calls.iter().filter(|c| c.caller == sig).collect();
        calls.sort_by_key(|c| c.line);
        let mut said = Vec::new();
        let mut outside: Vec<String> = Vec::new();
        let mut next: Vec<(String, FnLite)> = Vec::new();
        for c in &calls {
            if let Some(s) = signal_of(c) {
                said.push(s);
                continue;
            }
            let ar = m.canonical_arity(&c.module, &c.fun, c.arity);
            if let Some(callee) = m.fns.get(&c.module).and_then(|fs| fs.iter().find(|x| x.name == c.fun && x.arity == ar)) {
                if let Some((kind, level, text)) = records_only(m, &c.module, callee, 3, memo) {
                    // A log is read by its message, which is what you grep
                    // production for; a metric by the helper's name, since its
                    // event is usually assembled from the helper's arguments.
                    let short = c.module.rsplit('.').next().unwrap_or(&c.module);
                    let text = if kind == "log" { text } else { format!("{short}.{}", c.fun) };
                    said.push(Signal { kind, level, text, line: c.line });
                    continue;
                }
                let itself = c.module == module && callee.name == f.name && callee.arity == f.arity;
                let queued = next.iter().any(|(md, x)| *md == c.module && x.name == callee.name && x.arity == callee.arity);
                if !itself && !queued {
                    next.push((c.module.clone(), callee.clone()));
                }
            } else if !elixir::is_stdlib(&c.module) && !c.module.starts_with(':') {
                // Not the app's own code: a library, an API, or functions a
                // library generates in the app (`MyApp.Repo.all/1`).
                let name = format!("{}.{}", c.module, c.fun);
                if !outside.contains(&name) {
                    outside.push(name);
                }
            }
        }
        let verdict = if !said.is_empty() { "visible" } else if !outside.is_empty() { "blind" } else { "quiet" };
        out.push(Item::Step(StepItem {
            module: module.to_string(),
            path: file.path.clone(),
            rel: file.rel.clone(),
            name: f.name.clone(),
            arity: f.arity,
            line: f.line,
            end: f.end,
            hop: hop + 1,
            parent,
            verdict,
            signals: said,
            outside,
        }));
        if hop < depth {
            for (md, callee) in next {
                visit(m, &md, &callee, hop + 1, Some(id.clone()), depth, seen, memo, out);
            }
        }
    }
    for (md, f) in starts {
        visit(m, md, f, 0, None, depth, &mut seen, &mut memo, &mut out);
    }
    out
}

fn apply_step(m: &ProjectModel, name: &str, arg: &str, cur: &Val) -> Result<(Val, u8), String> {
    let items = match cur {
        Val::Many(_, items) => items.clone(),
        _ => vec![],
    };
    Ok(match name {
        "called_by" => {
            let d = depth_of(arg, name)?;
            (Val::Many(Kind::Sites, called_by(m, cur, d)), d)
        }
        "reaches" => {
            let d = depth_of(arg, name)?;
            (Val::Many(Kind::Sites, calls(m, cur, d)?), d)
        }
        "used_by" => {
            let Val::One(r) = cur else { unreachable!("kind-checked") };
            // A behaviour the project defines: what it asks of its implementers.
            let asks = m.module(&r.module).map(|(_, b)| b.callbacks.clone()).unwrap_or_default();
            let mut out: Vec<(usize, Item)> = Vec::new();
            for (f, module) in m.modules() {
                if let Some(u) = module.uses.iter().find(|u| u.module == r.module) {
                    let marks = (!asks.is_empty()).then(|| {
                        asks.iter()
                            .map(|cb| CallbackMark {
                                name: cb.name.clone(),
                                arity: cb.arity,
                                line: m.fns.get(&module.name).and_then(|fs| fs.iter().find(|x| x.name == cb.name && x.arity == cb.arity)).map(|x| x.line),
                                declared: cb.line,
                            })
                            .collect::<Vec<_>>()
                    });
                    let missing = marks.as_ref().map_or(0, |ms| ms.iter().filter(|x| x.line.is_none()).count());
                    out.push((missing, Item::Module(ModItem { module: module.name.clone(), path: f.path.clone(), rel: f.rel.clone(), line: u.line, how: Some(u.how), count: None, callbacks: marks })));
                }
            }
            // Incomplete implementers first: they are the finding.
            out.sort_by_key(|o| std::cmp::Reverse(o.0));
            (Val::Many(Kind::Modules, out.into_iter().map(|(_, i)| i).collect()), 1)
        }
        "within" | "outside" => {
            if arg.is_empty() {
                return Err(format!("`{name}()` needs a part of the app — `{name}(MyAppWeb)`."));
            }
            let scope = resolve_scope(m, arg)?;
            let keep = name == "within";
            (Val::Many(cur.kind(), items.into_iter().filter(|i| in_scope(i.far(), &scope) == keep).collect()), 1)
        }
        "modules" => {
            let named = named_of(arg, name)?;
            let keep = |md: &str| named.as_ref().is_none_or(|p| glob(p, md.rsplit('.').next().unwrap_or("")));
            let found: Vec<Item> = match cur {
                // Everything under a module — itself included.
                Val::One(r) => modules_under(m, &r.module),
                Val::Many(Kind::Modules, _) => items,
                _ => {
                    // From calls: the modules on the far end — the callers for
                    // `called_by()`, the called for `reaches()` — with a count.
                    let sites = cur.kind() == Kind::Sites;
                    let mut order: Vec<String> = Vec::new();
                    let mut by: BTreeMap<String, ModItem> = BTreeMap::new();
                    for i in &items {
                        let module = match i {
                            // A module's calls to itself are not what it depends on.
                            Item::Site(s) if s.target.module == s.module => continue,
                            Item::Site(_) => i.far().to_string(),
                            other => other.module().to_string(),
                        };
                        let Some((f, mi)) = m.module(&module) else { continue };
                        let e = by.entry(module.clone()).or_insert_with(|| {
                            order.push(module.clone());
                            ModItem { module: module.clone(), path: f.path.clone(), rel: f.rel.clone(), line: mi.line, how: None, count: sites.then_some(0), callbacks: None }
                        });
                        if let Some(c) = e.count.as_mut() {
                            *c += 1;
                        }
                    }
                    order.into_iter().filter_map(|k| by.remove(&k)).map(Item::Module).collect()
                }
            };
            (Val::Many(Kind::Modules, found.into_iter().filter(|i| keep(i.module())).collect()), 1)
        }
        "functions" => {
            let named = named_of(arg, name)?;
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            let mut push = |module: &str, f: &FnLite| {
                if named.as_ref().is_some_and(|p| !glob(p, &f.name)) {
                    return;
                }
                if seen.insert(fid(module, &f.name, f.arity)) {
                    out.extend(fn_item(m, module, f));
                }
            };
            match cur {
                Val::One(_) | Val::Many(Kind::Modules, _) => {
                    for (md, f) in fns_of(m, cur)? {
                        push(&md, &f);
                    }
                }
                _ => {
                    for i in &items {
                        if let Item::Site(s) = i {
                            // The function on the far end of the call.
                            let (md, fname, ar) = if s.out {
                                (s.target.module.as_str(), s.target.fun.as_str(), s.target.arity)
                            } else if let Some(c) = &s.caller {
                                (s.module.as_str(), c.name.as_str(), c.arity)
                            } else {
                                continue;
                            };
                            if let Some(f) = m.fns.get(md).and_then(|fs| fs.iter().find(|f| f.name == fname && f.arity == ar)) {
                                push(md, f);
                            }
                        }
                    }
                }
            }
            (Val::Many(Kind::Functions, out), 1)
        }
        "unit_tests" => {
            let d = depth_of(arg, name)?;
            (Val::Many(Kind::Tests, unit_tests(m, &fns_of(m, cur)?, d)), d)
        }
        "untested" | "only_called_inside" | "largest" => {
            let fns = fns_of(m, cur)?;
            let found: Vec<Item> = match name {
                "untested" => {
                    let tested: HashSet<String> = m.all_tests().flat_map(|(_, t)| t.calls.iter().map(|c| target_id(m, c))).collect();
                    fns.iter()
                        .filter(|(md, f)| !f.private && !tested.contains(&fid(md, &f.name, f.arity)))
                        .filter_map(|(md, f)| fn_item(m, md, f))
                        .collect()
                }
                "only_called_inside" => fns
                    .iter()
                    .filter(|(_, f)| !f.private)
                    .filter_map(|(md, f)| {
                        let id = fid(md, &f.name, f.arity);
                        let callers: Vec<(String, String)> = m
                            .modules()
                            .flat_map(|(_, mi)| mi.calls.iter().filter(|c| target_id(m, c) == id).map(move |c| (mi.name.clone(), c.caller.clone())))
                            .collect();
                        if callers.is_empty() || callers.iter().any(|(cm, _)| cm != md) {
                            return None;
                        }
                        let mut who: Vec<String> = callers.into_iter().map(|(_, c)| c).collect();
                        who.sort();
                        who.dedup();
                        fn_item_with(m, md, f, Some(format!("called by {}", who.join(", "))))
                    })
                    .collect(),
                _ => {
                    let n = if arg.is_empty() {
                        5
                    } else {
                        arg.parse::<usize>().ok().filter(|n| (1..=100).contains(n)).ok_or("`largest()` takes how many — `largest(5)`.")?
                    };
                    let mut all = fns.clone();
                    all.sort_by(|a, b| b.1.size.cmp(&a.1.size).then(a.0.cmp(&b.0)).then(a.1.name.cmp(&b.1.name)));
                    all.iter().take(n).filter_map(|(md, f)| fn_item(m, md, f)).collect()
                }
            };
            (Val::Many(Kind::Functions, found), 1)
        }
        "cycles" => {
            let names: Vec<String> = match cur {
                Val::One(r) => modules_under(m, &r.module).iter().map(|i| i.module().to_string()).collect(),
                _ => items.iter().map(|i| i.module().to_string()).collect(),
            };
            (Val::Many(Kind::Cycles, cycles(m, &names)), 1)
        }
        "signals" => {
            let d = if arg.is_empty() { 3 } else { depth_of(arg, name)? };
            (Val::Many(Kind::Steps, signals(m, &fns_of(m, cur)?, d)), d)
        }
        "expect_none" => (Val::Verdict(items.is_empty(), items), 1),
        _ => unreachable!("checked against STEPS"),
    })
}

fn err(text: &str, start: usize, end: usize, message: String) -> QError {
    QError { message, start: utf16_at(text, start), end: utf16_at(text, end) }
}

/// Run a query against the model.
pub fn run(m: &ProjectModel, text: &str) -> Answer {
    let mut answer = Answer {
        status: "ok",
        unfollowed: m.unfollowed(),
        partial: m.partial(),
        skipped: m.skipped(),
        generation: m.generation,
        ..Default::default()
    };
    let fail = |mut a: Answer, e: QError| {
        a.status = "error";
        a.error = Some(e);
        a
    };
    if text.trim().is_empty() {
        return fail(answer, err(text, 0, 0, "Start with a module or a function — or `functions(named: \"…\")` / `modules(named: \"…\")` to find one.".into()));
    }
    let parts = split_pipe(text);
    let (at, seg) = parts[0];
    let src = seg.trim();
    let span = (at + seg.find(src).unwrap_or(0), at + seg.find(src).unwrap_or(0) + src.len());

    let mut cur = match split_call(src) {
        Some((name, arg)) if source(name).is_some() => {
            let s = source(name).expect("checked");
            let named = match named_of(arg, name) {
                Ok(n) => n,
                Err(e) => return fail(answer, err(text, span.0, span.1, e)),
            };
            // Every function in the codebase answers nothing in particular.
            if s.gives == Kind::Functions && named.is_none() {
                return fail(answer, err(text, span.0, span.1, "`functions()` would list the whole project — narrow it with `functions(named: \"handle_*\")`, or start from a module: `MyApp.Billing |> functions()`.".into()));
            }
            let items: Vec<Item> = if s.gives == Kind::Functions {
                m.modules()
                    .flat_map(|(f, module)| {
                        module.functions.iter().map(move |x| {
                            let lite = FnLite::from(x);
                            Item::Fn(FnItem {
                                module: module.name.clone(),
                                path: f.path.clone(),
                                rel: f.rel.clone(),
                                name: x.name.clone(),
                                arity: x.arity,
                                line: x.line,
                                end: x.end_line,
                                private: lite.private,
                                size: lite.size,
                                clauses: lite.clauses,
                                detail: None,
                            })
                        })
                    })
                    .collect()
            } else {
                m.modules()
                    .map(|(f, module)| mod_item(f, module))
                    .collect()
            };
            let keep = |i: &Item| match (i, &named) {
                (_, None) => true,
                (Item::Fn(f), Some(p)) => glob(p, &f.name),
                (other, Some(p)) => glob(p, other.module().rsplit('.').next().unwrap_or("")),
            };
            Val::Many(s.gives, items.into_iter().filter(keep).collect())
        }
        _ if src.is_empty() => {
            return fail(answer, err(text, 0, 0, "Start with a module or a function — or `functions(named: \"…\")` / `modules(named: \"…\")` to find one.".into()))
        }
        _ => match resolve_ref(m, src) {
            Ok(r) if r.fun.is_none() && namespace(m, src).is_some() => Val::Many(Kind::Modules, modules_under(m, &namespace(m, src).expect("checked"))),
            Ok(r) => {
                let (fun_lines, path) = match m.module(&r.module) {
                    Some((f, _)) => {
                        let fl = r.fun.as_ref().and_then(|fun| {
                            m.fns.get(&r.module)?.iter().find(|x| &x.name == fun && r.arity.is_none_or(|a| a == x.arity)).map(|x| (x.line, x.end))
                        });
                        (fl, Some(f.path.clone()))
                    }
                    None => (None, None),
                };
                answer.origin = Some(Origin {
                    module: r.module.clone(),
                    fun: r.fun.clone(),
                    arity: r.arity,
                    in_project: m.in_project(&r.module),
                    ink: ink(m, &r.module),
                    path,
                    line: fun_lines.map(|l| l.0),
                    end: fun_lines.map(|l| l.1),
                });
                Val::One(r)
            }
            // `MyApp` — no module of its own: every module under it.
            Err(e) => match namespace(m, src) {
                Some(ns) => Val::Many(Kind::Modules, modules_under(m, &ns)),
                None => return fail(answer, err(text, span.0, span.1, e)),
            },
        },
    };

    let mut label_of = src.to_string();
    for (at, seg) in &parts[1..] {
        let t = seg.trim();
        let s0 = at + seg.find(t).unwrap_or(0);
        let span = (s0, s0 + t.len());
        let Some((name, arg)) = split_call(t) else {
            let msg = if t.is_empty() {
                "A `|>` with no step after it.".to_string()
            } else {
                format!("`{t}` is not a step — a step looks like `called_by()`.")
            };
            return fail(answer, err(text, span.0, span.1, msg));
        };
        if name == "named" {
            return fail(answer, err(text, span.0, span.1, "`named` is an option now — `functions(named: \"handle_*\")`, `modules(named: \"*Controller\")`.".into()));
        }
        let Some(st) = step(name) else {
            // `calls` was `reaches`'s first name; say which, rather than guess `called_by`.
            let near = if name == "calls" {
                step("reaches")
            } else {
                STEPS.iter().find(|s| s.name.starts_with(&name[..name.len().min(4)]) || name.starts_with(s.name))
            };
            let msg = match near {
                Some(n) => format!("No step `{name}()` — did you mean `{}()`?", n.name),
                None => format!("No step `{name}()`. Press ? for the list."),
            };
            return fail(answer, err(text, span.0, span.1, msg));
        };
        let kind = cur.kind();
        // A module in, a module-level answer out — read by the modules on the
        // other end. A later step clears it.
        answer.level = (matches!(name, "called_by" | "reaches") && matches!(kind, Kind::Modref | Kind::Modules)).then_some("module");
        if !st.fits(kind) {
            let takes = st.takes.iter().map(|t| t.words()).collect::<Vec<_>>().join(" or ");
            return fail(answer, err(text, span.0, span.1, format!("`{name}()` takes {takes} — here it gets {} from `{}`.", kind.words(), label_of.split_whitespace().collect::<Vec<_>>().join(" "))));
        }
        match apply_step(m, name, arg, &cur) {
            Ok((next, d)) => {
                if matches!(name, "called_by" | "reaches" | "unit_tests" | "signals") {
                    answer.depth = d;
                }
                if name == "untested" {
                    answer.total = Some(fns_of(m, &cur).map(|f| f.iter().filter(|(_, x)| !x.private).count() as u32).unwrap_or(0));
                }
                cur = next;
            }
            Err(e) => return fail(answer, err(text, span.0, span.1, e)),
        }
        answer.shape = match name {
            "largest" => Some("ranked"),
            "untested" => Some("untested"),
            "only_called_inside" => Some("inside"),
            _ => None,
        };
        label_of = t.to_string();
    }

    answer.kind = Some(cur.kind());
    match cur {
        Val::One(_) => {}
        Val::Many(_, items) => answer.items = items,
        Val::Verdict(ok, items) => {
            answer.holds = Some(ok);
            answer.items = items;
        }
    }
    // Labels for every module the answer names.
    let mut names: BTreeSet<String> = BTreeSet::new();
    if let Some(o) = &answer.origin {
        names.insert(o.module.clone());
    }
    for i in &answer.items {
        names.insert(i.module().to_string());
        match i {
            Item::Site(s) => {
                names.insert(s.target.module.clone());
            }
            Item::Cycle(c) => names.extend(c.modules.iter().cloned()),
            _ => {}
        }
    }
    answer.labels = names.into_iter().map(|n| (m.label(&n), n)).map(|(l, n)| (n, l)).collect();
    answer
}

#[cfg(test)]
mod tests;
