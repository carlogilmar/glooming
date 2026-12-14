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
        )
    }
    fn words(self) -> &'static str {
        match self {
            Takes::Ref => "a module or a function",
            Takes::Modref => "a module",
            Takes::Sites => "call sites",
            Takes::Modules => "modules",
            Takes::Functions => "functions",
        }
    }
    fn short(self) -> &'static str {
        match self {
            Takes::Ref => "ref",
            Takes::Modref => "module",
            Takes::Sites => "sites",
            Takes::Modules => "modules",
            Takes::Functions => "functions",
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

pub const STEPS: &[Step] = &[
    Step { name: "called_by", takes: &[Takes::Ref, Takes::Functions, Takes::Modules], gives: Gives::Kind(Kind::Sites),
        doc: "every call into it — depth: N follows the callers' callers", ex: "MyApp.Billing.charge/2 |> called_by(depth: 3)", arg: Some("depth: N"), optional: true },
    // `reaches`, not `calls`: beside `called_by` the two read as one thing, and
    // "reach" is already the Woop's word for exactly this picture. Not
    // `internal_calls` — the answer goes out to other modules too. `calls` is
    // gone, not aliased: one name per thing.
    Step { name: "reaches", takes: &[Takes::Ref, Takes::Functions], gives: Gives::Kind(Kind::Sites),
        doc: "everything it calls, here and in other modules — the Woop's reach; depth: N keeps going", ex: "MyApp.Checkout.complete/1 |> reaches()", arg: Some("depth: N"), optional: true },
    Step { name: "used_by", takes: &[Takes::Modref], gives: Gives::Kind(Kind::Modules),
        doc: "modules that `use` it or declare it as @behaviour", ex: "Oban.Worker |> used_by()", arg: None, optional: false },
    Step { name: "functions", takes: &[Takes::Modref, Takes::Sites, Takes::Modules], gives: Gives::Kind(Kind::Functions),
        doc: "a module's functions, public and private — or the functions call sites are in; named: filters", ex: "MyApp.Billing |> functions(named: \"mark_*\")", arg: Some("named: \"…\""), optional: true },
    Step { name: "modules", takes: &[Takes::Sites, Takes::Functions], gives: Gives::Kind(Kind::Modules),
        doc: "the modules they are in; named: filters", ex: "MyApp.Repo |> called_by() |> modules()", arg: Some("named: \"…\""), optional: true },
    Step { name: "within", takes: &[Takes::Sites, Takes::Modules, Takes::Functions], gives: Gives::Same,
        doc: "only what is inside one part of the app", ex: "… |> within(MyAppWeb)", arg: Some("part"), optional: false },
    Step { name: "expect_none", takes: &[Takes::Sites, Takes::Modules, Takes::Functions], gives: Gives::Kind(Kind::Verdict),
        doc: "a claim: this should find nothing", ex: "… |> expect_none()", arg: None, optional: false },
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
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Item {
    Site(Site),
    Module(ModItem),
    Fn(FnItem),
}

impl Item {
    fn module(&self) -> &str {
        match self {
            Item::Site(s) => &s.module,
            Item::Module(m) => &m.module,
            Item::Fn(f) => &f.module,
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
        None => {
            let r = resolve_ref(m, src).ok()?;
            if r.fun.is_some() { Kind::Fnref } else { Kind::Modref }
        }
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
        target: {
            let at = m.module(&c.module).and_then(|(tf, _)| {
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
            let mut out = Vec::new();
            for (f, module) in m.modules() {
                if let Some(u) = module.uses.iter().find(|u| u.module == r.module) {
                    out.push(Item::Module(ModItem { module: module.name.clone(), path: f.path.clone(), rel: f.rel.clone(), line: u.line, how: Some(u.how), count: None }));
                }
            }
            (Val::Many(Kind::Modules, out), 1)
        }
        "within" => {
            if arg.is_empty() {
                return Err("`within()` needs a part of the app — `within(MyAppWeb)`.".into());
            }
            let scope = resolve_scope(m, arg)?;
            (Val::Many(cur.kind(), items.into_iter().filter(|i| in_scope(i.module(), &scope)).collect()), 1)
        }
        "modules" => {
            let named = named_of(arg, name)?;
            let sites = cur.kind() == Kind::Sites;
            let mut order: Vec<String> = Vec::new();
            let mut by: BTreeMap<String, ModItem> = BTreeMap::new();
            for i in &items {
                let (module, path, rel, line) = match i {
                    Item::Site(s) => (&s.module, &s.path, &s.rel, s.line),
                    Item::Fn(f) => (&f.module, &f.path, &f.rel, f.line),
                    Item::Module(x) => (&x.module, &x.path, &x.rel, x.line),
                };
                let line = m.module(module).map_or(line, |(_, mi)| mi.line);
                let e = by.entry(module.clone()).or_insert_with(|| {
                    order.push(module.clone());
                    ModItem { module: module.clone(), path: path.clone(), rel: rel.clone(), line, how: None, count: sites.then_some(0) }
                });
                if let Some(c) = e.count.as_mut() {
                    *c += 1;
                }
            }
            let keep = |i: &ModItem| named.as_ref().is_none_or(|p| glob(p, i.module.rsplit('.').next().unwrap_or("")));
            (Val::Many(Kind::Modules, order.into_iter().filter_map(|k| by.remove(&k)).filter(keep).map(Item::Module).collect()), 1)
        }
        "functions" => {
            let named = named_of(arg, name)?;
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            let mut push = |module: &str, f: &FnLite| {
                if named.as_ref().is_some_and(|p| !glob(p, &f.name)) {
                    return;
                }
                if seen.insert(format!("{module}.{}/{}", f.name, f.arity)) {
                    out.extend(fn_item(m, module, f));
                }
            };
            // One module: its functions, in source order — the Woop's surface.
            if let Val::One(r) = cur {
                if !m.in_project(&r.module) {
                    return Err(format!("`{}` is not in this project, so its functions cannot be read.", r.module));
                }
                for f in m.fns.get(&r.module).into_iter().flatten() {
                    push(&r.module, f);
                }
            }
            for i in &items {
                match i {
                    Item::Site(s) => {
                        if let Some(c) = &s.caller {
                            if let Some(f) = m.fns.get(&s.module).and_then(|fs| fs.iter().find(|f| f.name == c.name && f.arity == c.arity)) {
                                push(&s.module, f);
                            }
                        }
                    }
                    Item::Module(x) => {
                        for f in m.fns.get(&x.module).into_iter().flatten() {
                            push(&x.module, f);
                        }
                    }
                    Item::Fn(_) => {}
                }
            }
            (Val::Many(Kind::Functions, out), 1)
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
                            Item::Fn(FnItem {
                                module: module.name.clone(),
                                path: f.path.clone(),
                                rel: f.rel.clone(),
                                name: x.name.clone(),
                                arity: x.arity,
                                line: x.line,
                                end: x.end_line,
                                private: x.visibility == crate::parse::Visibility::Private,
                            })
                        })
                    })
                    .collect()
            } else {
                m.modules()
                    .map(|(f, module)| Item::Module(ModItem { module: module.name.clone(), path: f.path.clone(), rel: f.rel.clone(), line: module.line, how: None, count: None }))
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
            Err(e) => return fail(answer, err(text, span.0, span.1, e)),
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
        if !st.fits(kind) {
            let takes = st.takes.iter().map(|t| t.words()).collect::<Vec<_>>().join(" or ");
            return fail(answer, err(text, span.0, span.1, format!("`{name}()` takes {takes} — here it gets {} from `{}`.", kind.words(), label_of.split_whitespace().collect::<Vec<_>>().join(" "))));
        }
        match apply_step(m, name, arg, &cur) {
            Ok((next, d)) => {
                if matches!(name, "called_by" | "reaches") {
                    answer.depth = d;
                }
                cur = next;
            }
            Err(e) => return fail(answer, err(text, span.0, span.1, e)),
        }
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
        if let Item::Site(s) = i {
            names.insert(s.target.module.clone());
        }
    }
    answer.labels = names.into_iter().map(|n| (m.label(&n), n)).map(|(l, n)| (n, l)).collect();
    answer
}

#[cfg(test)]
mod tests;
