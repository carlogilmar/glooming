//! Elixir outline extraction.
//!
//! The grammar has no `function_definition` node — in tree-sitter-elixir
//! *everything* is a `call`. `def foo(x) do … end` is a call to the identifier
//! `def` whose arguments contain another call (`foo(x)`) plus a do-block. So we
//! walk for calls whose target identifier is `def`/`defp`/`defmacro`/`defmacrop`
//! and dig the name and arity out of the argument shapes:
//!
//! ```text
//! def foo(a, b) do …          call(def, args[ call(foo, args[a, b]) ], do_block)
//! def foo do …                call(def, args[ identifier(foo) ], do_block)
//! def foo(a), do: a           call(def, args[ call(foo, args[a]), keywords ])
//! def foo(a) when guard do …  call(def, args[ binary_operator(when, call(foo…)) ])
//! def foo(a, b \\ nil) do …   arity 2, min_arity 1
//! ```

use super::kinds;
use super::{
    Call, CallbackDef, Dep, DepKind, FileKind, FnInfo, ModuleInfo, Outline, Place, Range,
    RemoteFn, TestFacts, Use, UseHow, Visibility,
};
use std::collections::HashMap;
use crate::error::{AppError, AppResult};
use tree_sitter::{Node, Parser};

pub fn parse(source: &str) -> AppResult<Outline> {
    parse_checked(source).map(|(outline, _)| outline)
}

/// `parse`, plus whether tree-sitter had to recover from errors — a file saved
/// mid-edit still yields what can be read, and the project model counts it as
/// partly read rather than quietly dropping what it could not see.
pub fn parse_checked(source: &str) -> AppResult<(Outline, bool)> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_elixir::LANGUAGE.into())
        .map_err(|e| AppError::Parse(format!("loading elixir grammar: {e}")))?;

    let tree = parser
        .parse(source, None)
        .ok_or_else(|| AppError::Parse("tree-sitter returned no tree".into()))?;

    let root = tree.root_node();
    let partial = root.has_error();

    // A config script has no modules at all, so it is decided before the walk.
    if kinds::looks_like_config(root, source) {
        return Ok((Outline {
            lang: "elixir".into(),
            kind: FileKind::Config,
            modules: Vec::new(),
            config: Some(kinds::config_info(root, source)),
            tests: None,
        }, partial));
    }

    let mut modules = Vec::new();
    collect_modules(root, source, &mut modules);

    // A test suite is a module, but a `use …Case` one — and the blocks that
    // suit a module (surface, treemap, reach) say nothing useful about it.
    if let Some(tests) = test_suite(root, source) {
        return Ok((Outline {
            lang: "elixir".into(),
            kind: FileKind::Test,
            modules,
            config: None,
            tests: Some(tests),
        }, partial));
    }

    // A module with nothing in it is not a module worth describing.
    let kind = if modules.iter().any(|m| !m.functions.is_empty()) {
        FileKind::Module
    } else {
        FileKind::Plain
    };

    Ok((Outline {
        lang: "elixir".into(),
        kind,
        modules,
        config: None,
        tests: None,
    }, partial))
}

/// The first `defmodule` whose body uses a case template.
fn test_suite(root: Node, src: &str) -> Option<super::TestInfo> {
    fn find<'a>(node: Node<'a>, src: &str) -> Option<(String, Node<'a>)> {
        if node.kind() == "call" && call_target(node, src).as_deref() == Some("defmodule") {
            let name = arguments_of(node)
                .and_then(|a| a.named_child(0))
                .map(|n| text(n, src).to_string());
            if let (Some(name), Some(body)) = (name, do_block(node)) {
                if kinds::looks_like_test(body, src) {
                    return Some((name, body));
                }
            }
        }
        let mut cursor = node.walk();
        let found = node.named_children(&mut cursor).find_map(|c| find(c, src));
        found
    }

    let (name, body) = find(root, src)?;
    Some(kinds::test_info(&name, body, src))
}

// ---------------------------------------------------------------- modules ---

/// Walk the whole tree for `defmodule` calls. Recursive so nested modules are
/// found too, even though we only expect one module per file.
fn collect_modules(node: Node, src: &str, out: &mut Vec<ModuleInfo>) {
    if node.kind() == "call" && call_target(node, src).as_deref() == Some("defmodule") {
        if let Some(m) = module_from_call(node, src) {
            out.push(m);
        }
        // Don't descend: nested modules inside this one are collected by
        // module_from_call's own scan of the body.
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_modules(child, src, out);
    }
}

fn module_from_call(node: Node, src: &str) -> Option<ModuleInfo> {
    let args = arguments_of(node)?;
    let name_node = args.named_child(0)?;
    let name = text(name_node, src).to_string();

    let body = do_block(node)?;
    let mut functions = Vec::new();
    let mut refs = Vec::new();
    collect_functions(body, src, &mut functions, &mut refs);

    // An alias written above the `defmodule` — at the top of the file, or in
    // the module around this one — holds inside it too.
    let mut table = node.parent().map(|p| alias_table(p, src)).unwrap_or_default();
    table.extend(alias_table(body, src));
    let mut deps = resolve_deps(&table, &refs, &name);
    let mut cx = CallCx { src, table: &table, current: &name, locals: &functions, calls: Vec::new(), unfollowed: 0, place: String::new(), places: Vec::new() };
    collect_calls(body, &mut cx);
    let (calls, unfollowed) = (cx.calls, cx.unfollowed);
    let places = dsl_deps(&calls, cx.places, &name, &mut deps);
    let uses = collect_uses(body, src, &table);
    let callbacks = collect_callbacks(body, src);

    // A behaviour with a view of its own. Broadway is the first.
    let behaviour = super::broadway::uses_broadway(body, src)
        .then(|| super::Behaviour::Broadway(super::broadway::broadway_info(&name, body, src)));

    Some(ModuleInfo {
        name,
        line: line_of(node),
        doc: attribute_text(body, src, "moduledoc"),
        doc_range: attribute_range(body, src, "moduledoc"),
        functions,
        deps,
        places,
        behaviour,
        calls,
        uses,
        unfollowed,
        callbacks,
    })
}

/// `@callback charge(t, opts) :: result` — name and arity, from the head on the
/// left of the `::`.
fn collect_callbacks(body: Node, src: &str) -> Vec<CallbackDef> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        if child.kind() == "block" {
            out.extend(collect_callbacks(child, src));
            continue;
        }
        if attribute_name(child, src).as_deref() != Some("callback") {
            continue;
        }
        let Some(spec) = field_or_nth(child, "operand", 0).and_then(arguments_of).and_then(|a| a.named_child(0)) else { continue };
        let head = if spec.kind() == "binary_operator" { spec.named_child(0) } else { Some(spec) };
        let Some(head) = head else { continue };
        let (name, arity) = match head.kind() {
            "call" => match call_target(head, src) {
                Some(n) => (n, count_args(head, src).0),
                None => continue,
            },
            "identifier" => (text(head, src).to_string(), 0),
            _ => continue,
        };
        out.push(CallbackDef { name, arity, line: line_of(child) });
    }
    out
}

// ------------------------------------------------------------------ tests ---

/// Every `test` in a suite, with the calls it makes. Own body, then the setups
/// in scope (module, then its describe), then any local helper those call —
/// followed through, so a test that calls `build_invoice()` which calls
/// `Billing.charge/2` counts as calling it.
pub fn test_facts(source: &str) -> Vec<TestFacts> {
    let mut parser = Parser::new();
    if parser.set_language(&tree_sitter_elixir::LANGUAGE.into()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(source, None) else { return Vec::new() };
    let mut out = Vec::new();
    fn modules<'a>(node: Node<'a>, src: &str, out: &mut Vec<Node<'a>>) {
        if node.kind() == "call" && call_target(node, src).as_deref() == Some("defmodule") {
            out.push(node);
            return;
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            modules(ch, src, out);
        }
    }
    let mut mods = Vec::new();
    modules(tree.root_node(), source, &mut mods);
    for m in mods {
        let Some(name) = arguments_of(m).and_then(|a| a.named_child(0)).map(|n| text(n, source).to_string()) else { continue };
        let Some(body) = do_block(m) else { continue };
        let table = alias_table(body, source);
        let mut functions = Vec::new();
        let mut refs = Vec::new();
        collect_functions(body, source, &mut functions, &mut refs);
        let mut cx = CallCx { src: source, table: &table, current: &name, locals: &functions, calls: Vec::new(), unfollowed: 0, place: String::new(), places: Vec::new() };
        collect_calls(body, &mut cx);
        let helpers = cx.calls;
        let mut suite = Suite { src: source, table: &table, module: &name, locals: &functions, helpers: &helpers, out: &mut out };
        suite.walk(body, None, &[]);
    }
    out
}

struct Suite<'a, 'o> {
    src: &'a str,
    table: &'a HashMap<String, String>,
    module: &'a str,
    locals: &'a [FnInfo],
    helpers: &'a [Call],
    out: &'o mut Vec<TestFacts>,
}

impl Suite<'_, '_> {
    /// Calls written anywhere under `node`, as the test module sees them.
    fn calls_in(&self, node: Node, skip_first_arg: bool) -> Vec<Call> {
        let mut cx = CallCx { src: self.src, table: self.table, current: self.module, locals: self.locals, calls: Vec::new(), unfollowed: 0, place: String::new(), places: Vec::new() };
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "arguments" && skip_first_arg {
                let mut ac = child.walk();
                for (i, arg) in child.named_children(&mut ac).enumerate() {
                    if i > 0 {
                        walk_calls(arg, "test", &mut cx);
                    }
                }
            } else if child.kind() != "identifier" {
                walk_calls(child, "test", &mut cx);
            }
        }
        cx.calls
    }

    /// `setup do … end`, `setup :name`, `setup [:a, :b]` — the calls they make.
    fn setup_calls(&self, node: Node) -> Vec<Call> {
        let mut calls = self.calls_in(node, false);
        // A named setup is a local function: its calls come in through the helpers.
        if let Some(arg) = arguments_of(node).and_then(|a| a.named_child(0)) {
            let mut names = Vec::new();
            if arg.kind() == "atom" {
                names.push(text(arg, self.src).trim_start_matches(':').to_string());
            } else if arg.kind() == "list" {
                let mut c = arg.walk();
                for a in arg.named_children(&mut c).filter(|a| a.kind() == "atom") {
                    names.push(text(a, self.src).trim_start_matches(':').to_string());
                }
            }
            for n in names {
                if let Some(f) = self.locals.iter().find(|f| f.name == n) {
                    calls.push(Call { caller: "setup".into(), module: self.module.to_string(), fun: f.name.clone(), arity: f.arity, line: line_of(arg), arg: None, at: None });
                }
            }
        }
        calls
    }

    fn walk(&mut self, body: Node, describe: Option<String>, inherited: &[Call]) {
        // Setups first: they apply to every test in scope, wherever they are written.
        let mut scope: Vec<Call> = inherited.to_vec();
        let mut cursor = body.walk();
        let children: Vec<Node> = body.named_children(&mut cursor).collect();
        for child in &children {
            if child.kind() == "call" && matches!(call_target(*child, self.src).as_deref(), Some("setup") | Some("setup_all")) {
                scope.extend(self.setup_calls(*child));
            }
        }
        for child in children {
            if child.kind() == "block" {
                self.walk(child, describe.clone(), &scope);
                continue;
            }
            if child.kind() != "call" {
                continue;
            }
            match call_target(child, self.src).as_deref() {
                Some("describe") => {
                    let name = arguments_of(child).and_then(|a| a.named_child(0)).map(|n| unquote(text(n, self.src)));
                    if let Some(b) = do_block(child) {
                        self.walk(b, name, &scope);
                    }
                }
                Some("test") => {
                    let name = arguments_of(child).and_then(|a| a.named_child(0)).map(|n| unquote(text(n, self.src))).unwrap_or_default();
                    let mut calls = self.calls_in(child, true);
                    calls.extend(scope.iter().cloned());
                    let range = Range::of(child);
                    let calls = self.follow(calls);
                    self.out.push(TestFacts { module: self.module.to_string(), describe: describe.clone(), name, line: range.start, end: range.end, calls });
                }
                _ => {}
            }
        }
    }

    /// Through the file's own helpers: a call to a local function is replaced by
    /// what that function calls, until nothing local is left.
    fn follow(&self, calls: Vec<Call>) -> Vec<Call> {
        let mut out = Vec::new();
        let mut todo = calls;
        let mut seen = std::collections::HashSet::new();
        while let Some(c) = todo.pop() {
            if c.module != self.module {
                out.push(c);
                continue;
            }
            let sig = format!("{}/{}", c.fun, c.arity);
            if !seen.insert(sig.clone()) {
                continue;
            }
            todo.extend(self.helpers.iter().filter(|h| h.caller == sig).cloned());
        }
        out.sort_by_key(|c| c.line);
        out
    }
}

// ----------------------------------------------------------------- calls ---
// Every call, for Gloom-lang. `collect_refs` above is the reach diagram's: it
// keeps aliased modules only, on purpose. Queries need all of it — full names,
// local calls, captures — and to know what they could not follow.

struct CallCx<'a> {
    src: &'a str,
    table: &'a HashMap<String, String>,
    current: &'a str,
    locals: &'a [FnInfo],
    calls: Vec<Call>,
    unfollowed: u32,
    /// The key of the macro entry being walked; empty in a function.
    place: String,
    places: Vec<Place>,
}


/// `Repo` → `MyApp.Repo`, `Billing.Invoice` → `MyApp.Billing.Invoice`, through
/// the first segment; anything not aliased is already a full name.
fn resolve_alias(table: &HashMap<String, String>, written: &str) -> String {
    let (first, rest) = written.split_once('.').map_or((written, None), |(a, b)| (a, Some(b)));
    match (table.get(first), rest) {
        (Some(full), Some(rest)) => format!("{full}.{rest}"),
        (Some(full), None) => full.clone(),
        _ => written.to_string(),
    }
}

/// Walk every def clause of a module body, with the clause's signature known,
/// and every macro written beside them (`actions do`, `plug`, `schema do`).
fn collect_calls(body: Node, cx: &mut CallCx) {
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        if child.kind() == "call" {
            if let Some(f) = fn_from_call(child, cx.src) {
                clause_calls(child, &f.signature(), cx);
                continue;
            }
            dsl_walk(child, &mut Vec::new(), cx);
        }
        // `@transformers [AddEntry, …]` names modules too; a typespec's
        // `Foo.t()` is a type, not a call, and docs are prose.
        if let Some(attr) = attribute_name(child, cx.src).filter(|a| !NOT_DSL_ATTRS.contains(&a.as_str())) {
            if let Some(operand) = field_or_nth(child, "operand", 0).and_then(arguments_of) {
                open_place(child, format!("@{attr}"), cx);
                dsl_walk(operand, &mut vec![format!("@{attr}")], cx);
                cx.place.clear();
            }
        }
        if child.kind() == "block" {
            collect_calls(child, cx);
        }
    }
}

/// Module-body calls that are not the module's design: directives, and nested
/// modules (read as modules of their own). `use X` itself is in `uses`; the
/// modules in its options (`domain: Ledger`, `fragments: [Passkey]`) are read.
const NOT_DSL: &[&str] = &[
    "defmodule", "defimpl", "defprotocol", "alias", "import", "require", "quote",
    "defstruct", "defexception", "defoverridable", "defguard", "defguardp",
];

const NOT_DSL_ATTRS: &[&str] = &[
    "moduledoc", "doc", "typedoc", "spec", "type", "typep", "opaque", "callback", "macrocallback",
    "behaviour", "impl", "derive", "compile", "dialyzer", "deprecated", "external_resource",
];

/// The module's macros — an Ash resource is nearly all of them. A module named
/// in one (`change Settle`, `belongs_to :user, User`, `plug Auth`) is recorded
/// as a reference from where it sits, `actions › create :settle › change`; a
/// call written in one (`change fn cs, _ -> Ledger.post(cs) end`) as the call
/// it is, from the same place. Leaving both out read every change, check and
/// related resource as having no callers at all.
fn dsl_walk(node: Node, path: &mut Vec<String>, cx: &mut CallCx) {
    match node.kind() {
        "call" if child_of_kind(node, "dot").is_some() => {
            let before = cx.calls.len();
            visit_call(node, "", cx);
            let here = path.join(" › ");
            for c in &mut cx.calls[before..] {
                c.at = Some(here.clone());
                c.caller = cx.place.clone();
            }
            for part in [arguments_of(node), do_block(node)].into_iter().flatten() {
                dsl_walk(part, path, cx);
            }
            return;
        }
        "call" => {
            let Some(name) = call_target(node, cx.src) else { return };
            if NOT_DSL.contains(&name.as_str()) || DEF_KEYWORDS.contains(&name.as_str()) {
                return;
            }
            let first = arguments_of(node).and_then(|a| a.named_child(0));
            if name == "use" {
                let Some(args) = arguments_of(node) else { return };
                path.push(format!("use {}", first.map_or("", |f| text(f, cx.src))));
                let opened = cx.place.is_empty();
                if opened {
                    open_place(node, path.join(" "), cx);
                }
                let mut cursor = args.walk();
                for opt in args.named_children(&mut cursor).skip(1) {
                    dsl_walk(opt, path, cx);
                }
                if opened {
                    cx.place.clear();
                }
                path.pop();
                return;
            }
            let atom = first.filter(|f| f.kind() == "atom").map(|f| text(f, cx.src).to_string());
            // What the entry is called where it is drawn: `create :plan`,
            // `resource FulfillmentLine`, `scope "/"`.
            let named = first.and_then(|f| match f.kind() {
                "atom" | "string" => Some(text(f, cx.src).to_string()),
                "alias" => Some(last_segment(text(f, cx.src)).to_string()),
                // `policy action_type(:read)` — short enough to tell the
                // policies apart by, and to find in the code.
                _ => Some(text(f, cx.src)).filter(|t| t.len() <= 40 && !t.contains('\n')).map(str::to_string),
            });
            path.push(match &atom {
                Some(a) => format!("{name} {a}"),
                None => name.clone(),
            });
            // The entry a reference is drawn from: the second level under a
            // section (`actions › create :plan`), or a one-line entry at the top
            // (`plug Auth`, `field :a, Type`).
            let opened = cx.place.is_empty() && (path.len() == 2 || (path.len() == 1 && do_block(node).is_none()));
            if opened {
                open_place(node, named.map_or(name.clone(), |n| format!("{name} {n}")), cx);
            }
            let before = cx.calls.len();
            push_local(&name, call_arity(node, cx.src) as u8, line_of(node), "", cx);
            let here = path.join(" › ");
            for c in &mut cx.calls[before..] {
                c.at = Some(here.clone());
                c.caller = cx.place.clone();
            }
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                dsl_walk(child, path, cx);
            }
            if opened {
                cx.place.clear();
            }
            path.pop();
        }
        // `change __MODULE__.Noted` — a module nested in this one.
        "dot" if node.named_child(0).is_some_and(|l| text(l, cx.src) == "__MODULE__")
            && node.named_child(1).is_some_and(|r| r.kind() == "alias") =>
        {
            let nested = text(node.named_child(1).unwrap(), cx.src);
            cx.calls.push(Call {
                caller: cx.place.clone(),
                module: format!("{}.{nested}", cx.current),
                fun: String::new(),
                arity: 0,
                line: line_of(node),
                arg: None,
                at: Some(path.join(" › ")),
            });
        }
        "alias" => {
            let written = text(node, cx.src);
            cx.calls.push(Call {
                caller: cx.place.clone(),
                module: resolve_alias(cx.table, written),
                fun: String::new(),
                arity: 0,
                line: line_of(node),
                arg: None,
                at: Some(path.join(" › ")),
            });
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                dsl_walk(child, path, cx);
            }
        }
    }
}

fn open_place(node: Node, label: String, cx: &mut CallCx) {
    let range = Range::of(node);
    // The key rides in the reach block's comma-separated callers.
    cx.place = format!("{}@{}", label.replace(',', ";"), range.start);
    cx.places.push(Place { label, key: cx.place.clone(), line: range.start, end: range.end });
}

/// The macros' references into the reach diagram's deps — the app's own
/// modules only, since a resource names `Ash.Type.String` and every
/// extension it uses, and drawn those bury it. A module named, not called, is
/// drawn as the word that named it (`Settle · change`). Only the places that
/// reach something are kept: forty attributes reaching nothing are a wall.
fn dsl_deps(calls: &[Call], places: Vec<Place>, current: &str, deps: &mut Vec<Dep>) -> Vec<Place> {
    let mut used = std::collections::HashSet::new();
    for c in calls.iter().filter(|c| c.at.is_some() && !c.caller.is_empty()) {
        if c.module == current || c.module.starts_with(':') || classify(&c.module, current) != DepKind::App {
            continue;
        }
        let name = if c.fun.is_empty() {
            let at = c.at.as_deref().unwrap_or("");
            let leaf = at.rsplit(" › ").next().unwrap_or(at);
            leaf.split(' ').next().unwrap_or(leaf).to_string()
        } else {
            format!("{}/{}", c.fun, c.arity)
        };
        let dep = match deps.iter_mut().position(|d| d.module == c.module) {
            Some(i) => &mut deps[i],
            None => {
                deps.push(Dep { module: c.module.clone(), kind: DepKind::App, functions: Vec::new() });
                deps.last_mut().expect("just pushed")
            }
        };
        match dep.functions.iter_mut().find(|f| f.name == name) {
            Some(f) if !f.callers.contains(&c.caller) => f.callers.push(c.caller.clone()),
            Some(_) => {}
            None => dep.functions.push(RemoteFn { name, callers: vec![c.caller.clone()] }),
        }
        used.insert(c.caller.clone());
    }
    places.into_iter().filter(|p| used.contains(&p.key)).collect()
}

/// One clause: everything except its head. `def f(a), do: x` keeps its body in
/// the arguments' keywords, so only the FIRST argument — the head — is skipped.
fn clause_calls(clause: Node, caller: &str, cx: &mut CallCx) {
    let mut cursor = clause.walk();
    for child in clause.named_children(&mut cursor) {
        if child.kind() == "arguments" {
            let mut ac = child.walk();
            for (i, arg) in child.named_children(&mut ac).enumerate() {
                if i > 0 {
                    walk_calls(arg, caller, cx);
                }
            }
        } else if child.kind() != "identifier" {
            walk_calls(child, caller, cx);
        }
    }
}

fn walk_calls(node: Node, caller: &str, cx: &mut CallCx) {
    match node.kind() {
        "call" => visit_call(node, caller, cx),
        // `&format/1` — a local function captured, not called, but used all the same.
        "binary_operator" if operator_text(node, cx.src).as_deref() == Some("/") && is_captured(node, cx.src) => {
            if let (Some(left), Some(right)) = (node.named_child(0), node.named_child(1)) {
                if left.kind() == "identifier" {
                    if let Ok(arity) = text(right, cx.src).parse::<u8>() {
                        push_local(text(left, cx.src), arity, line_of(node), caller, cx);
                    }
                }
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk_calls(child, caller, cx);
    }
}

/// Is this `x/2` the operand of a `&` capture?
fn is_captured(slash: Node, src: &str) -> bool {
    slash
        .parent()
        .filter(|p| p.kind() == "unary_operator")
        .is_some_and(|p| operator_text(p, src).as_deref() == Some("&"))
}

fn visit_call(node: Node, caller: &str, cx: &mut CallCx) {
    let has_args = arguments_of(node).is_some();
    if let Some(dot) = child_of_kind(node, "dot") {
        let (Some(left), Some(right)) = (dot.named_child(0), dot.named_child(1)) else {
            return; // `fun.(x)` — an anonymous function, called
        };
        if right.kind() != "identifier" {
            return;
        }
        let written = text(left, cx.src);
        let module = if written == "__MODULE__" {
            cx.current.to_string()
        } else {
            match left.kind() {
                "alias" => resolve_alias(cx.table, written),
                "atom" => written.to_string(), // `:ets.lookup(…)`
                // `user.name` is a field; `mod.run()` is a call nobody can follow.
                _ => {
                    if has_args {
                        cx.unfollowed += 1;
                    }
                    return;
                }
            }
        };
        // `&Billing.charge/2` — no arguments, and the arity is the capture's.
        let arity = if !has_args {
            match node.parent() {
                Some(p) if p.kind() == "binary_operator" && is_captured(p, cx.src) => {
                    p.named_child(1).and_then(|n| text(n, cx.src).parse::<u8>().ok()).unwrap_or(0)
                }
                _ => call_arity(node, cx.src) as u8,
            }
        } else {
            call_arity(node, cx.src) as u8
        };
        // The first argument is kept for the calls that say something in
        // production: the event's name, the log's message, the span's name.
        let says = module == ":telemetry" || module == "Logger" || module.ends_with("Tracer");
        let arg = says
            .then(|| arguments_of(node).and_then(|a| a.named_child(0)))
            .flatten()
            .map(|a| {
                let t = text(a, cx.src).split_whitespace().collect::<Vec<_>>().join(" ");
                if t.chars().count() > 80 { format!("{}…", t.chars().take(79).collect::<String>()) } else { t }
            });
        cx.calls.push(Call {
            caller: caller.to_string(),
            module,
            fun: text(right, cx.src).to_string(),
            arity,
            line: line_of(node),
            arg,
            at: None,
        });
        return;
    }
    let Some(name) = call_target(node, cx.src) else { return };
    if name == "apply" {
        cx.unfollowed += 1;
        return;
    }
    let arity = call_arity(node, cx.src) as u8;
    push_local(&name, arity, line_of(node), caller, cx);
}

/// A local call counts only when the module defines it — `is_nil`, `raise` and
/// imported functions are not this module's, and guessing would be worse than
/// leaving them out. A call within a default-argument range is the function's
/// identity, its top arity.
fn push_local(name: &str, arity: u8, line: u32, caller: &str, cx: &mut CallCx) {
    if let Some(f) = cx.locals.iter().find(|f| f.name == name && f.min_arity <= arity && arity <= f.arity) {
        cx.calls.push(Call {
            caller: caller.to_string(),
            module: cx.current.to_string(),
            fun: f.name.clone(),
            arity: f.arity,
            line,
            arg: None,
            at: None,
        });
    }
}

/// `use Oban.Worker, …` and `@behaviour MyApp.PaymentProvider`.
fn collect_uses(body: Node, src: &str, table: &HashMap<String, String>) -> Vec<Use> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        if child.kind() == "call" && call_target(child, src).as_deref() == Some("use") {
            if let Some(first) = arguments_of(child).and_then(|a| a.named_child(0)) {
                if first.kind() == "alias" {
                    out.push(Use { module: resolve_alias(table, text(first, src)), line: line_of(child), how: UseHow::Use });
                }
            }
        } else if attribute_name(child, src).as_deref() == Some("behaviour") {
            let first = field_or_nth(child, "operand", 0)
                .and_then(arguments_of)
                .and_then(|a| a.named_child(0));
            if let Some(first) = first.filter(|f| f.kind() == "alias") {
                out.push(Use { module: resolve_alias(table, text(first, src)), line: line_of(child), how: UseHow::Behaviour });
            }
        } else if child.kind() == "block" {
            out.extend(collect_uses(child, src, table));
        }
    }
    out
}

/// Elixir's standard library, by root namespace — what the query graph inks grey.
pub fn is_stdlib(module: &str) -> bool {
    STDLIB.contains(&module.split('.').next().unwrap_or(module))
}

// ------------------------------------------------------------------ deps ---

/// A use of something outside this module, before the alias table is applied.
struct Ref {
    /// The local `name/arity` doing the calling.
    caller: String,
    /// The name as written — `Repo`, `String`, or an `as:` shorthand.
    prefix: String,
    /// `insert/1`, or `%User{}` for a struct literal.
    call: String,
}

/// Local name → full module, from the module's `alias` directives.
///
/// Three forms, all confirmed against the grammar rather than guessed:
///   alias MyApp.Repo                  args[ alias ]
///   alias MyApp.{User, Profile}       args[ dot[ alias, tuple[alias, …] ] ]
///   alias MyApp.Settings, as: S       args[ alias, keywords[ pair[…] ] ]
fn alias_table(body: Node, src: &str) -> HashMap<String, String> {
    let mut table = HashMap::new();
    let mut cursor = body.walk();

    for child in body.named_children(&mut cursor) {
        if child.kind() != "call" || call_target(child, src).as_deref() != Some("alias") {
            continue;
        }
        let Some(args) = arguments_of(child) else { continue };
        let Some(first) = args.named_child(0) else { continue };

        match first.kind() {
            // `alias MyApp.{User, Profile}` — one directive, several modules.
            "dot" => {
                let Some(base) = first.named_child(0) else { continue };
                let Some(tuple) = child_of_kind(first, "tuple") else { continue };
                let base = text(base, src);
                let mut tc = tuple.walk();
                for leaf in tuple.named_children(&mut tc) {
                    let leaf = text(leaf, src);
                    table.insert(last_segment(leaf).to_string(), format!("{base}.{leaf}"));
                }
            }
            "alias" => {
                let full = text(first, src).to_string();
                // `, as: S` renames it; otherwise the last segment is the name.
                let local = alias_as(args, src).unwrap_or_else(|| last_segment(&full).to_string());
                table.insert(local, full);
            }
            _ => {}
        }
    }
    table
}

/// The `as: S` half of an alias directive.
fn alias_as(args: Node, src: &str) -> Option<String> {
    let keywords = child_of_kind(args, "keywords")?;
    let pair = child_of_kind(keywords, "pair")?;
    let key = pair.named_child(0)?;
    if !text(key, src).starts_with("as") {
        return None;
    }
    Some(text(pair.named_child(1)?, src).to_string())
}

fn last_segment(module: &str) -> &str {
    module.rsplit('.').next().unwrap_or(module)
}

/// Elixir's own standard library — the part nobody needs pointed out.
// `MapSet` was missing, and `signals()` called every step that builds a set
// *blind* — as though it had left the app.
const STDLIB: &[&str] = &[
    "Kernel", "String", "Enum", "Map", "MapSet", "List", "Keyword", "Tuple", "Atom", "Integer", "Float",
    "Range", "Stream", "Task", "Agent", "GenServer", "Supervisor", "DynamicSupervisor", "PartitionSupervisor",
    "Registry", "Process", "Node", "Port", "File", "IO", "Path", "System", "Code", "Module", "Macro",
    "Regex", "Date", "Time", "DateTime", "NaiveDateTime", "Calendar", "URI", "Base", "Bitwise",
    "Access", "Application", "Config", "Exception", "Logger", "Protocol", "Record", "Version",
    "Function", "Inspect", "Enumerable", "Collectable", "StringIO", "OptionParser", "Duration",
];

fn classify(module: &str, current: &str) -> DepKind {
    let root = |m: &str| m.split('.').next().unwrap_or(m).to_string();
    if root(module) == root(current) {
        DepKind::App
    } else if STDLIB.contains(&root(module).as_str()) {
        DepKind::Std
    } else {
        DepKind::Lib
    }
}

/// Turn raw references into the dependency list, resolving each prefix through
/// the alias table.
///
/// **Only aliased modules count.** A bare `String.trim/1` or `Enum.map/2` is a
/// call, not a declared dependency — the `alias` list at the top of the file is
/// what the author chose to depend on, and drowning that in stdlib noise buries
/// the one thing worth seeing.
fn resolve_deps(table: &HashMap<String, String>, refs: &[Ref], current: &str) -> Vec<Dep> {
    let mut deps: Vec<Dep> = Vec::new();

    for r in refs {
        // A full name of the app's own (`MyApp.Billing.charge(…)`, no alias)
        // is as declared a dependency as an aliased one; Ash code writes them
        // so more often than not.
        let module = match table.get(&r.prefix) {
            Some(m) => m.clone(),
            None if r.prefix.contains('.') && classify(&r.prefix, current) == DepKind::App => r.prefix.clone(),
            None => continue,
        };

        // The module itself is not a dependency of itself.
        if module == current {
            continue;
        }

        let dep = match deps.iter_mut().find(|d| d.module == module) {
            Some(d) => d,
            None => {
                deps.push(Dep {
                    kind: classify(&module, current),
                    module,
                    functions: Vec::new(),
                });
                deps.last_mut().expect("just pushed")
            }
        };

        match dep.functions.iter_mut().find(|f| f.name == r.call) {
            Some(f) => {
                if !f.callers.contains(&r.caller) {
                    f.callers.push(r.caller.clone());
                }
            }
            None => dep.functions.push(RemoteFn {
                name: r.call.clone(),
                callers: vec![r.caller.clone()],
            }),
        }
    }
    deps
}

/// Collect every reference to something outside the module from one function's
/// body: qualified calls (`Repo.insert(cs)`) and struct literals (`%User{}`).
fn collect_refs(node: Node, src: &str, caller: &str, out: &mut Vec<Ref>) {
    match node.kind() {
        // `Repo.insert(changeset)` — a call whose target is a dot.
        "call" => {
            if let Some(dot) = child_of_kind(node, "dot") {
                if let (Some(left), Some(right)) = (dot.named_child(0), dot.named_child(1)) {
                    if left.kind() == "alias" && right.kind() == "identifier" {
                        out.push(Ref {
                            caller: caller.to_string(),
                            prefix: text(left, src).to_string(),
                            call: format!("{}/{}", text(right, src), call_arity(node, src)),
                        });
                    }
                }
            }
        }
        // `%User{}` — a struct literal is a dependency on the struct's module.
        "struct" => {
            if let Some(name) = node.named_child(0) {
                if name.kind() == "alias" {
                    out.push(Ref {
                        caller: caller.to_string(),
                        prefix: text(name, src).to_string(),
                        call: format!("%{}{{}}", text(name, src)),
                    });
                }
            }
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_refs(child, src, caller, out);
    }
}

/// Arity of a remote call, **accounting for the pipe**.
///
/// `attrs |> Repo.insert()` is written with no arguments but calls `insert/1`:
/// the pipe passes the left-hand side as the first argument. Reporting
/// `insert/0` would name a function that does not exist.
fn call_arity(node: Node, src: &str) -> usize {
    let written = arguments_of(node)
        .map(|a| {
            let mut c = a.walk();
            a.named_children(&mut c).count()
        })
        .unwrap_or(0);

    let piped = node
        .parent()
        .filter(|p| p.kind() == "binary_operator")
        .filter(|p| operator_text(*p, src).as_deref() == Some("|>"))
        // Only the right-hand side of a pipe receives the piped value.
        .and_then(|p| p.named_child(1))
        .map(|right| right.id() == node.id())
        .unwrap_or(false);

    written + usize::from(piped)
}

// -------------------------------------------------------------- functions ---

const DEF_KEYWORDS: [&str; 4] = ["def", "defp", "defmacro", "defmacrop"];

/// Collect definitions from a module body. Clauses of the same `name/arity`
/// collapse into one entry, counted — one row per function is what a reader
/// wants, not one per clause.
fn collect_functions(body: Node, src: &str, out: &mut Vec<FnInfo>, refs: &mut Vec<Ref>) {
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        // A def can be wrapped in a block, or sit directly in the do_block.
        if child.kind() == "call" {
            if let Some(f) = fn_from_call(child, src) {
                // Walk this clause for what it reaches while we know whose it is.
                collect_refs(child, src, &f.signature(), refs);
                push_clause(out, f);
                continue;
            }
        }
        // Anything else that might contain defs (a `block`, an `if`, …).
        if child.kind() == "block" {
            collect_functions(child, src, out, refs);
        }
    }
}

/// Merge a freshly-parsed clause into the accumulating list.
fn push_clause(out: &mut Vec<FnInfo>, f: FnInfo) {
    if let Some(existing) = out
        .iter_mut()
        .find(|e| e.name == f.name && e.arity == f.arity && e.visibility == f.visibility)
    {
        existing.clauses = existing.clauses.saturating_add(1);
        // Keep the first clause's position for jumping, but remember every
        // clause so selecting the row can highlight all of them.
        existing.clause_ranges.extend(f.clause_ranges);
        // A later clause may carry the @doc / @spec the first one lacked.
        if existing.doc.is_none() {
            existing.doc = f.doc;
            existing.doc_range = existing.doc_range.or(f.doc_range);
        }
        if existing.spec_range.is_none() {
            existing.spec_range = f.spec_range;
        }
        return;
    }
    out.push(f);
}

fn fn_from_call(node: Node, src: &str) -> Option<FnInfo> {
    let keyword = call_target(node, src)?;
    if !DEF_KEYWORDS.contains(&keyword.as_str()) {
        return None;
    }
    let visibility = if keyword.ends_with('p') && keyword != "def" {
        Visibility::Private
    } else {
        Visibility::Public
    };

    let args = arguments_of(node)?;
    let mut head = args.named_child(0)?;

    // `def foo(a) when is_x(a)` — the head hides on the left of the `when`.
    if head.kind() == "binary_operator" {
        head = field_or_nth(head, "left", 0).unwrap_or(head);
    }

    let (name, arity, min_arity) = match head.kind() {
        // `def foo(a, b)` — a nested call carries the name and the arg list.
        "call" => {
            let name = call_target(head, src)?;
            let (arity, defaults) = count_args(head, src);
            (name, arity, arity.saturating_sub(defaults))
        }
        // `def foo do` — no parens, no args.
        "identifier" => (text(head, src).to_string(), 0, 0),
        // Operator definitions (`def a + b`) and anything exotic: skip rather
        // than guess. Better a missing row than a wrong one.
        _ => return None,
    };

    let attrs = preceding_attrs(node, src);
    let range = Range::of(node);

    Some(FnInfo {
        name,
        arity,
        min_arity,
        visibility,
        line: range.start,
        end_line: range.end,
        clauses: 1,
        clause_ranges: vec![range],
        doc: attrs.doc,
        doc_range: attrs.doc_range,
        spec_range: attrs.spec_range,
    })
}

/// Returns (arity, number of arguments with defaults). `def f(a, b \\ nil)` is
/// callable as both `f/1` and `f/2`, which the UI renders as `f/1..2`.
fn count_args(head: Node, src: &str) -> (u8, u8) {
    let Some(args) = arguments_of(head) else {
        return (0, 0);
    };
    let mut arity = 0u8;
    let mut defaults = 0u8;
    let mut cursor = args.walk();
    for arg in args.named_children(&mut cursor) {
        // Trailing `opts \\ []` keyword lists are still one argument.
        arity = arity.saturating_add(1);
        if arg.kind() == "binary_operator" && operator_text(arg, src).as_deref() == Some("\\\\") {
            defaults = defaults.saturating_add(1);
        }
    }
    (arity, defaults)
}

// ------------------------------------------------------------ module attrs ---

/// `@moduledoc """…"""` — the first matching attribute in a body.
fn attribute_text(body: Node, src: &str, attr: &str) -> Option<String> {
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        if let Some(t) = attribute_value(child, src, attr) {
            return Some(t);
        }
        if child.kind() == "block" {
            if let Some(t) = attribute_text(child, src, attr) {
                return Some(t);
            }
        }
    }
    None
}

/// The attribute block sitting immediately above a definition.
///
/// Walks back through consecutive `@…` attributes — a definition is commonly
/// preceded by `@doc`, `@spec`, `@impl` in any order — and picks out the two
/// the UI cares about. Stops at the first non-attribute, since anything else
/// means the attributes belong to something further up.
#[derive(Default)]
struct Attrs {
    doc: Option<String>,
    doc_range: Option<Range>,
    spec_range: Option<Range>,
}

fn preceding_attrs(node: Node, src: &str) -> Attrs {
    let mut attrs = Attrs::default();
    let mut prev = node.prev_named_sibling();

    while let Some(p) = prev {
        let Some(name) = attribute_name(p, src) else {
            break;
        };
        match name.as_str() {
            "doc" => {
                if attrs.doc.is_none() {
                    attrs.doc = attribute_value(p, src, "doc");
                    attrs.doc_range = Some(Range::of(p));
                }
            }
            "spec" => {
                // Several @specs can stack for multi-clause functions; the one
                // nearest the definition is the one to show.
                if attrs.spec_range.is_none() {
                    attrs.spec_range = Some(Range::of(p));
                }
            }
            _ => {}
        }
        prev = p.prev_named_sibling();
    }
    attrs
}

/// Where a named attribute sits in a body, for styling.
fn attribute_range(body: Node, src: &str, attr: &str) -> Option<Range> {
    let mut cursor = body.walk();
    let found = body
        .named_children(&mut cursor)
        .find(|c| attribute_name(*c, src).as_deref() == Some(attr))
        .map(Range::of);
    found
}

/// The attribute name of an `@foo …` node, if this node is one.
fn attribute_name(node: Node, src: &str) -> Option<String> {
    if node.kind() != "unary_operator" {
        return None;
    }
    let operand = field_or_nth(node, "operand", 0)?;
    match operand.kind() {
        // `@doc "text"` — a call: target `doc`, arguments the value.
        "call" => call_target(operand, src),
        // `@required [:a]` where the grammar sees a bare identifier.
        "identifier" => Some(text(operand, src).to_string()),
        _ => None,
    }
}

fn attribute_value(node: Node, src: &str, attr: &str) -> Option<String> {
    if attribute_name(node, src).as_deref() != Some(attr) {
        return None;
    }
    let operand = field_or_nth(node, "operand", 0)?;
    let args = arguments_of(operand)?;
    let value = args.named_child(0)?;
    Some(unquote(text(value, src)))
}

/// Strip `"""` / `"` fencing and the common leading indent from a doc string.
fn unquote(raw: &str) -> String {
    let body = raw
        .trim()
        .trim_start_matches("~S")
        .trim_start_matches("\"\"\"")
        .trim_end_matches("\"\"\"")
        .trim_matches('"');
    let indent = body
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    body.lines()
        .map(|l| if l.len() >= indent { &l[indent..] } else { l })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

// ---------------------------------------------------------------- helpers ---

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    &src[node.byte_range()]
}

fn line_of(node: Node) -> u32 {
    node.start_position().row as u32 + 1
}

/// First named child of a given kind.
///
/// Necessary because the grammar names only *some* children: a `call` exposes
/// `target` as a field but its argument list is a plain `arguments` child with
/// no field name at all, so `child_by_field_name("arguments")` is always None.
/// Everything here goes through kind lookups with field lookups as a fallback.
fn child_of_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    let found = node.named_children(&mut cursor).find(|c| c.kind() == kind);
    found
}

fn field_or_nth<'a>(node: Node<'a>, field: &str, n: usize) -> Option<Node<'a>> {
    node.child_by_field_name(field)
        .or_else(|| node.named_child(n))
}

/// The argument list of a `call`.
fn arguments_of(node: Node) -> Option<Node> {
    child_of_kind(node, "arguments")
}

/// The identifier a `call` node targets, e.g. `def` or `create_user`.
fn call_target(node: Node, src: &str) -> Option<String> {
    let target = field_or_nth(node, "target", 0)?;
    match target.kind() {
        "identifier" | "alias" => Some(text(target, src).to_string()),
        _ => None,
    }
}

/// The operator token of a `binary_operator`. Operators are anonymous nodes, so
/// their *kind* is the literal symbol (`\\`, `when`, `|>`).
fn operator_text(node: Node, src: &str) -> Option<String> {
    if let Some(op) = node.child_by_field_name("operator") {
        return Some(text(op, src).to_string());
    }
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .find(|c| !c.is_named())
        .map(|c| c.kind().to_string());
    found
}

/// The `do … end` block hanging off a call.
fn do_block(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "do_block");
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"defmodule MyApp.Accounts do
  @moduledoc """
  Reads and writes for the users table.
  """

  import Ecto.Changeset

  @required [:email, :name]

  @doc "Creates a user from raw attrs."
  def create_user(attrs) do
    attrs |> normalize() |> Repo.insert()
  end

  def get_user(id) do
    Repo.get(User, id)
  end

  def get_user!(id), do: Repo.get!(User, id)

  def all, do: Repo.all(User)

  def search(term, opts \\ []) do
    {term, opts}
  end

  defp normalize(%{email: email} = attrs) when is_map(attrs) do
    attrs
  end

  defp normalize(attrs), do: attrs

  defp changeset(user, attrs) do
    cast(user, attrs, @required)
  end
end
"#;

    fn outline() -> Outline {
        parse(SAMPLE).expect("parses")
    }

    fn find<'a>(o: &'a Outline, sig: &str) -> &'a FnInfo {
        o.modules[0]
            .functions
            .iter()
            .find(|f| f.signature() == sig)
            .unwrap_or_else(|| panic!("no {sig} in {:?}", sigs(o)))
    }

    fn sigs(o: &Outline) -> Vec<String> {
        o.modules[0]
            .functions
            .iter()
            .map(|f| f.signature())
            .collect()
    }

    #[test]
    fn finds_the_module() {
        let o = outline();
        assert_eq!(o.modules.len(), 1);
        assert_eq!(o.modules[0].name, "MyApp.Accounts");
        assert_eq!(o.modules[0].line, 1);
        assert!(o.modules[0]
            .doc
            .as_deref()
            .unwrap()
            .starts_with("Reads and writes"));
    }

    #[test]
    fn separates_public_from_private() {
        let o = outline();
        let pub_count = o.modules[0]
            .functions
            .iter()
            .filter(|f| f.visibility == Visibility::Public)
            .count();
        let priv_count = o.modules[0]
            .functions
            .iter()
            .filter(|f| f.visibility == Visibility::Private)
            .count();
        assert_eq!(pub_count, 5, "public: {:?}", sigs(&o));
        assert_eq!(priv_count, 2, "private: {:?}", sigs(&o));
    }

    #[test]
    fn collapses_clauses_of_one_function() {
        let o = outline();
        // normalize/1 is defined twice (guard clause + passthrough).
        assert_eq!(find(&o, "normalize/1").clauses, 2);
        assert_eq!(find(&o, "create_user/1").clauses, 1);
    }

    #[test]
    fn handles_zero_arity_and_one_liners() {
        let o = outline();
        assert_eq!(find(&o, "all/0").arity, 0);
        let bang = find(&o, "get_user!/1");
        assert_eq!(bang.name, "get_user!");
        // A `, do:` one-liner starts and ends on the same line.
        assert_eq!(bang.line, bang.end_line);
    }

    #[test]
    fn records_default_arguments_as_an_arity_range() {
        let o = outline();
        let search = find(&o, "search/2");
        assert_eq!(search.arity, 2);
        assert_eq!(search.min_arity, 1, "callable as search/1 and search/2");
    }

    #[test]
    fn attaches_doc_attributes() {
        let o = outline();
        assert_eq!(
            find(&o, "create_user/1").doc.as_deref(),
            Some("Creates a user from raw attrs.")
        );
        assert!(find(&o, "get_user/1").doc.is_none());
    }

    #[test]
    fn line_numbers_point_at_the_definition() {
        let o = outline();
        let f = find(&o, "create_user/1");
        let line = SAMPLE.lines().nth(f.line as usize - 1).unwrap();
        assert!(line.contains("def create_user"), "got: {line}");
    }

#[test]
    fn every_clause_range_is_recorded() {
        let o = outline();
        let n = o.modules[0]
            .functions
            .iter()
            .find(|f| f.signature() == "normalize/1")
            .unwrap();
        // Two clauses: the guarded one, then the passthrough one-liner.
        assert_eq!(n.clauses, 2);
        assert_eq!(n.clause_ranges.len(), 2);
        assert!(n.clause_ranges[0].start < n.clause_ranges[1].start);
        // The jump target stays the first clause.
        assert_eq!(n.line, n.clause_ranges[0].start);
    }

    const WITH_SPECS: &str = r#"defmodule MyApp.Accounts do
  @doc "Creates a user."
  @spec create_user(map()) :: {:ok, User.t()} | {:error, term()}
  def create_user(attrs) do
    attrs
  end

  @spec get_user(integer()) :: User.t() | nil
  def get_user(id), do: id

  def undocumented(x), do: x
end
"#;

    #[test]
    fn finds_the_spec_above_a_definition() {
        let o = parse(WITH_SPECS).unwrap();
        let f = |sig: &str| {
            o.modules[0]
                .functions
                .iter()
                .find(|f| f.signature() == sig)
                .unwrap_or_else(|| panic!("missing {sig}"))
        };

        // @spec sits on line 3, the def on line 4 — the doc is above the spec,
        // so both must be found by walking back through the attribute block.
        let create = f("create_user/1");
        assert_eq!(create.spec_range.map(|r| r.start), Some(3));
        assert_eq!(create.doc_range.map(|r| r.start), Some(2));
        assert_eq!(create.doc.as_deref(), Some("Creates a user."));

        // A spec with no doc above it.
        assert_eq!(f("get_user/1").spec_range.map(|r| r.start), Some(8));
        assert!(f("get_user/1").doc_range.is_none());

        // Neither.
        assert!(f("undocumented/1").spec_range.is_none());
        assert!(f("undocumented/1").doc_range.is_none());
    }

    #[test]
    fn records_where_the_moduledoc_sits() {
        let o = outline();
        let r = o.modules[0].doc_range.expect("moduledoc range");
        // The heredoc spans lines 2-4 of the fixture.
        assert_eq!((r.start, r.end), (2, 4));
    }

    const DEPS_SAMPLE: &str = r#"defmodule MyApp.Accounts do
  alias MyApp.Repo
  alias MyApp.{User, Profile}
  alias MyApp.Accounts.Settings, as: S
  alias MyApp.Unused
  alias Ecto.Changeset

  def create_user(attrs) do
    %User{}
    |> Repo.insert()
  end

  def get_user(id), do: Repo.get(User, id)

  def touch, do: S.touch(1, 2)

  defp normalize(a), do: Changeset.cast(a, %{}, [])

  defp pure(a), do: a
end
"#;

    fn deps() -> Vec<crate::parse::Dep> {
        parse(DEPS_SAMPLE).unwrap().modules[0].deps.clone()
    }

    fn dep<'a>(all: &'a [crate::parse::Dep], module: &str) -> &'a crate::parse::Dep {
        all.iter()
            .find(|d| d.module == module)
            .unwrap_or_else(|| panic!("no {module} in {:?}", all.iter().map(|d| &d.module).collect::<Vec<_>>()))
    }

    #[test]
    fn resolves_every_alias_form() {
        let all = deps();
        // Plain, multi-alias braces, and an `as:` rename all resolve to full names.
        assert_eq!(dep(&all, "MyApp.Repo").module, "MyApp.Repo");
        assert_eq!(dep(&all, "MyApp.User").module, "MyApp.User");
        assert_eq!(dep(&all, "MyApp.Accounts.Settings").module, "MyApp.Accounts.Settings");
        // An alias that is never used is not a dependency.
        assert!(all.iter().all(|d| d.module != "MyApp.Unused"));
    }

    #[test]
    fn a_pipe_adds_one_to_the_arity() {
        let all = deps();
        let repo = dep(&all, "MyApp.Repo");
        let names: Vec<&str> = repo.functions.iter().map(|f| f.name.as_str()).collect();
        // `attrs |> Repo.insert()` is written with no arguments but calls insert/1.
        assert!(names.contains(&"insert/1"), "pipe arity: {names:?}");
        assert!(!names.contains(&"insert/0"), "insert/0 does not exist: {names:?}");
        // An unpiped call is counted as written.
        assert!(names.contains(&"get/2"), "{names:?}");
    }

    #[test]
    fn attributes_each_call_to_its_function() {
        let all = deps();
        let insert = dep(&all, "MyApp.Repo")
            .functions
            .iter()
            .find(|f| f.name == "insert/1")
            .unwrap();
        assert_eq!(insert.callers, vec!["create_user/1"]);

        let cast = dep(&all, "Ecto.Changeset")
            .functions
            .iter()
            .find(|f| f.name == "cast/3")
            .unwrap();
        assert_eq!(cast.callers, vec!["normalize/1"]);
    }

    #[test]
    fn struct_literals_count_as_dependencies() {
        let all = deps();
        let user = dep(&all, "MyApp.User");
        let names: Vec<&str> = user.functions.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"%User{}"), "{names:?}");
        // …and Repo.get(User, id) passes the module itself, which is not a call
        // on it, so User has exactly the struct plus nothing invented.
        assert_eq!(user.functions.len(), 1, "{names:?}");
    }

    #[test]
    fn classifies_by_distance_from_this_module() {
        let all = deps();
        assert_eq!(dep(&all, "MyApp.Repo").kind, crate::parse::DepKind::App);
        assert_eq!(dep(&all, "Ecto.Changeset").kind, crate::parse::DepKind::Lib);
    }

    #[test]
    fn only_aliased_modules_are_dependencies() {
        // String and Enum are called but never aliased: they are calls, not the
        // module's declared surface, and listing them buries the real ones.
        let o = parse(
            "defmodule MyApp.A do\n  alias MyApp.Repo\n\
               def f(a), do: a |> String.trim() |> Enum.count() |> Repo.insert()\nend",
        )
        .unwrap();
        let names: Vec<&str> = o.modules[0].deps.iter().map(|d| d.module.as_str()).collect();
        assert_eq!(names, vec!["MyApp.Repo"], "{names:?}");
    }

    #[test]
    fn a_module_is_not_its_own_dependency() {
        let o = parse(
            "defmodule MyApp.A do\n  def f, do: MyApp.A.g()\n  def g, do: 1\nend",
        )
        .unwrap();
        assert!(o.modules[0].deps.is_empty(), "{:?}", o.modules[0].deps);
    }

    #[test]
    fn empty_and_moduleless_files_do_not_panic() {
        assert_eq!(parse("").unwrap().modules.len(), 0);
        assert_eq!(parse("x = 1\n").unwrap().modules.len(), 0);
    }

    // ---- calls and uses, for Gloom-lang ----

    fn calls_of(src: &str) -> Vec<String> {
        let o = parse(src).unwrap();
        o.modules[0]
            .calls
            .iter()
            .map(|c| format!("{} -> {}.{}/{} @{}", c.caller, c.module, c.fun, c.arity, c.line))
            .collect()
    }

    #[test]
    fn calls_resolve_every_alias_form_and_full_names() {
        let c = calls_of(
            "defmodule MyApp.A do\n\
               alias MyApp.{Repo, Billing}\n\
               alias MyApp.Accounts.Settings, as: S\n\
               def f(x) do\n\
                 Repo.get(x)\n\
                 Billing.Invoice.new(x)\n\
                 S.load()\n\
                 Ecto.Changeset.change(x, a: 1)\n\
                 __MODULE__.g()\n\
               end\n\
               def g, do: :ok\n\
             end",
        );
        assert_eq!(
            c,
            vec![
                "f/1 -> MyApp.Repo.get/1 @5",
                "f/1 -> MyApp.Billing.Invoice.new/1 @6",
                "f/1 -> MyApp.Accounts.Settings.load/0 @7",
                "f/1 -> Ecto.Changeset.change/2 @8",
                "f/1 -> MyApp.A.g/0 @9",
            ],
            "{c:#?}"
        );
    }

    #[test]
    fn a_pipe_adds_one_and_local_calls_count_only_when_defined_here() {
        let c = calls_of(
            "defmodule MyApp.A do\n\
               alias MyApp.Repo\n\
               def f(x) do\n\
                 x |> normalize() |> Repo.insert()\n\
                 is_nil(x)\n\
               end\n\
               defp normalize(x), do: x\n\
             end",
        );
        assert_eq!(c, vec!["f/1 -> MyApp.A.normalize/1 @4", "f/1 -> MyApp.Repo.insert/1 @4"], "{c:#?}");
    }

    #[test]
    fn the_head_is_not_a_call_but_a_one_liners_body_is() {
        let c = calls_of(
            "defmodule MyApp.A do\n  alias MyApp.Repo\n  def f(id), do: Repo.get!(Thing, id)\nend",
        );
        assert_eq!(c, vec!["f/1 -> MyApp.Repo.get!/2 @3"], "{c:#?}");
    }

    #[test]
    fn captures_are_uses_and_default_arguments_resolve_to_the_identity() {
        let c = calls_of(
            "defmodule MyApp.A do\n\
               alias MyApp.Billing\n\
               def f(xs) do\n\
                 Enum.map(xs, &Billing.charge/2)\n\
                 Enum.map(xs, &g/1)\n\
                 g(1)\n\
               end\n\
               def g(a, b \\\\ nil), do: {a, b}\n\
             end",
        );
        assert_eq!(
            c,
            vec![
                "f/1 -> Enum.map/2 @4",
                "f/1 -> MyApp.Billing.charge/2 @4",
                "f/1 -> Enum.map/2 @5",
                "f/1 -> MyApp.A.g/2 @5",
                "f/1 -> MyApp.A.g/2 @6",
            ],
            "{c:#?}"
        );
    }

    #[test]
    fn fields_are_not_calls_and_dynamic_calls_are_counted_not_followed() {
        let o = parse(
            "defmodule MyApp.A do\n\
               def f(user, mod) do\n\
                 user.name\n\
                 mod.run(user)\n\
                 apply(mod, :run, [user])\n\
                 fun = fn x -> x end\n\
                 fun.(1)\n\
               end\n\
             end",
        )
        .unwrap();
        assert!(o.modules[0].calls.is_empty(), "{:?}", o.modules[0].calls);
        assert_eq!(o.modules[0].unfollowed, 2);
    }

    #[test]
    fn uses_and_behaviours_are_both_what_a_module_is_built_on() {
        let o = parse(
            "defmodule MyApp.Gateway do\n\
               use Oban.Worker, queue: :default\n\
               alias MyApp.PaymentProvider\n\
               @behaviour PaymentProvider\n\
               def perform(_), do: :ok\n\
             end",
        )
        .unwrap();
        let u: Vec<String> = o.modules[0].uses.iter().map(|u| format!("{:?} {} @{}", u.how, u.module, u.line)).collect();
        assert_eq!(u, vec!["Use Oban.Worker @2", "Behaviour MyApp.PaymentProvider @4"], "{u:?}");
    }

    #[test]
    fn aliases_above_the_module_and_modules_in_options_and_attributes() {
        let o = parse(
            "alias MyApp.Snapshot.{Address, Schema}\n\
             defmodule MyApp.Snapshot.Issuer do\n\
               use Schema, fragments: [Address.Shared]\n\
               @transformers [MyApp.AddEntry]\n\
               @spec f() :: Address.t()\n\
               field :address, Address.FeV1, :direccion\n\
               change __MODULE__.Noted\n\
             end",
        )
        .unwrap();
        let c: Vec<String> = o.modules[0].calls.iter().map(|c| format!("{} [{}] @{}", c.module, c.at.as_deref().unwrap_or(""), c.line)).collect();
        assert_eq!(
            c,
            vec![
                "MyApp.Snapshot.Address.Shared [use Schema] @3",
                "MyApp.AddEntry [@transformers] @4",
                "MyApp.Snapshot.Address.FeV1 [field :address] @6",
                "MyApp.Snapshot.Issuer.Noted [change] @7",
            ]
        );
    }

    #[test]
    fn macro_entries_are_drawn_in_the_reach() {
        let o = parse(
            "defmodule MyApp.Route do\n\
               actions do\n\
                 create :plan do\n\
                   change {MyApp.Route.Work, mode: :plan}\n\
                   change fn cs, _ -> MyApp.Stocks.typed(cs) end\n\
                 end\n\
                 read :list\n\
               end\n\
               relationships do\n\
                 belongs_to :order, MyApp.Orders\n\
                 belongs_to :driver, Ash.Type.UUID\n\
               end\n\
               def paged, do: MyApp.Repo.all(1)\n\
             end",
        )
        .unwrap();
        let m = &o.modules[0];
        let p: Vec<String> = m.places.iter().map(|p| format!("{} {}-{}", p.key, p.line, p.end)).collect();
        assert_eq!(p, vec!["create :plan@3 3-6", "belongs_to :order@10 10-10"]);
        let d: Vec<String> = m
            .deps
            .iter()
            .flat_map(|d| d.functions.iter().map(move |f| format!("{}.{} <- {}", d.module, f.name, f.callers.join("|"))))
            .collect();
        assert_eq!(
            d,
            vec![
                "MyApp.Repo.all/1 <- paged/0",
                "MyApp.Route.Work.change <- create :plan@3",
                "MyApp.Stocks.typed/1 <- create :plan@3",
                "MyApp.Orders.belongs_to <- belongs_to :order@10",
            ]
        );
    }

    #[test]
    fn calls_never_reach_the_wire() {
        let o = parse("defmodule MyApp.A do\n  def f, do: MyApp.B.g()\nend").unwrap();
        let json = serde_json::to_string(&o).unwrap();
        assert!(!json.contains("\"calls\"") && !json.contains("\"uses\""), "{json}");
    }

    #[test]
    fn a_broken_file_is_partly_read_not_refused() {
        let (o, partial) = parse_checked("defmodule MyApp.A do\n  def f(x), do: MyApp.B.g(x\n  def h, do: 1\nend").unwrap();
        assert!(partial);
        assert_eq!(o.modules.len(), 1);
    }

}



