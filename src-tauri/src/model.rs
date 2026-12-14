//! The project model: every Elixir file in a project, parsed, in memory — what
//! Gloom-lang asks its questions of (`IMPLEMENTATION_PLAN.md` §12).
//!
//! The index (`index.rs`) stays names only, for references; this is the rest.
//! Measured with the real parser, release build, one thread: 78,005 lines in
//! 0.34s — about 4.4µs a line — so it is built in the background on open, split
//! across cores, and kept **in memory only**. A disk cache at that speed would
//! mostly invent a staleness problem, the index's own argument.
//!
//! Freshness is incremental: [`refresh`] stats every file (mtime + size) and
//! re-parses only what changed. Test files are left out — a query asks about the
//! application's design, and "who calls `charge/2`" answered with forty tests is
//! an answer about the test suite.

use crate::commands::projects::{is_elixir, walk};
use crate::parse::{elixir, FnInfo, ModuleInfo, TestFacts, Visibility};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime};

/// The same ceiling `open_file` refuses above: a 2MB `.ex` is generated, not read.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    mtime: Option<SystemTime>,
    size: u64,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: String,
    pub rel: String,
    stamp: Option<Stamp>,
    pub modules: Vec<ModuleInfo>,
    pub lines: usize,
    /// tree-sitter recovered from errors: what it could read is here, the rest is not.
    pub partial: bool,
    /// Not read at all — binary, not UTF-8, or over [`MAX_BYTES`].
    pub skipped: bool,
    /// A test file's tests, with what each calls. Empty for an app file.
    pub tests: Vec<TestFacts>,
}

/// A function as the queries need it: where it is and which arities it answers to.
#[derive(Debug, Clone)]
pub struct FnLite {
    pub name: String,
    pub arity: u8,
    pub min_arity: u8,
    pub line: u32,
    pub end: u32,
    pub private: bool,
    /// Lines across every clause — what you would read, not the first clause.
    pub size: u32,
    pub clauses: u8,
}

impl From<&FnInfo> for FnLite {
    fn from(f: &FnInfo) -> Self {
        FnLite {
            name: f.name.clone(),
            arity: f.arity,
            min_arity: f.min_arity,
            line: f.line,
            end: f.end_line,
            private: f.visibility == Visibility::Private,
            size: f.clause_ranges.iter().map(|r| r.end.saturating_sub(r.start) + 1).sum(),
            clauses: f.clauses,
        }
    }
}

#[derive(Debug, Default)]
pub struct ProjectModel {
    pub root: String,
    pub generation: u64,
    /// Sorted by relative path, so every answer comes out in the same order.
    pub files: Vec<FileEntry>,
    /// The test files, apart: a query about the design is not answered by the
    /// test suite, but `unit_tests()` and `untested()` ask about it directly.
    pub tests: Vec<FileEntry>,
    /// Module name → (file index, module index).
    pub by_module: HashMap<String, (usize, usize)>,
    /// Module name → its functions.
    pub fns: HashMap<String, Vec<FnLite>>,
    /// Names the project calls or `use`s that it does not define.
    pub externals: BTreeSet<String>,
    /// Every dot-prefix of every module: what `within(…)` accepts.
    pub namespaces: BTreeSet<String>,
    /// Each name's shortest unique dot-suffix — the chip's rule.
    pub labels: HashMap<String, String>,
    pub ms: u128,
}

impl ProjectModel {
    pub fn modules(&self) -> impl Iterator<Item = (&FileEntry, &ModuleInfo)> {
        self.files.iter().flat_map(|f| f.modules.iter().map(move |m| (f, m)))
    }

    pub fn module(&self, name: &str) -> Option<(&FileEntry, &ModuleInfo)> {
        self.by_module.get(name).map(|&(f, m)| (&self.files[f], &self.files[f].modules[m]))
    }

    pub fn in_project(&self, name: &str) -> bool {
        self.by_module.contains_key(name)
    }

    pub fn lines(&self) -> usize {
        self.files.iter().map(|f| f.lines).sum()
    }

    pub fn partial(&self) -> u32 {
        self.files.iter().filter(|f| f.partial).count() as u32
    }

    pub fn skipped(&self) -> u32 {
        self.files.iter().filter(|f| f.skipped).count() as u32
    }

    pub fn unfollowed(&self) -> u32 {
        self.modules().map(|(_, m)| m.unfollowed).sum()
    }

    /// A call's identity: a call within a default-argument range is the
    /// function's top arity, which is how the function is named everywhere else.
    pub fn canonical_arity(&self, module: &str, fun: &str, arity: u8) -> u8 {
        self.fns
            .get(module)
            .and_then(|fs| fs.iter().find(|f| f.name == fun && f.min_arity <= arity && arity <= f.arity))
            .map_or(arity, |f| f.arity)
    }

    pub fn label(&self, name: &str) -> String {
        self.labels.get(name).cloned().unwrap_or_else(|| name.to_string())
    }

    /// Every test in the project, with the file it is in.
    pub fn all_tests(&self) -> impl Iterator<Item = (&FileEntry, &TestFacts)> {
        self.tests.iter().flat_map(|f| f.tests.iter().map(move |t| (f, t)))
    }

    fn index(&mut self) {
        self.files.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.tests.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.by_module.clear();
        self.fns.clear();
        self.namespaces.clear();
        self.externals.clear();
        for (fi, f) in self.files.iter().enumerate() {
            for (mi, m) in f.modules.iter().enumerate() {
                // Two files defining one module: the first, in path order, wins.
                self.by_module.entry(m.name.clone()).or_insert((fi, mi));
                self.fns.entry(m.name.clone()).or_insert_with(|| m.functions.iter().map(FnLite::from).collect());
                let parts: Vec<&str> = m.name.split('.').collect();
                for i in 1..=parts.len() {
                    self.namespaces.insert(parts[..i].join("."));
                }
            }
        }
        let mut externals = BTreeSet::new();
        for (_, m) in self.modules() {
            for c in &m.calls {
                if !self.by_module.contains_key(&c.module) {
                    externals.insert(c.module.clone());
                }
            }
            for u in &m.uses {
                if !self.by_module.contains_key(&u.module) {
                    externals.insert(u.module.clone());
                }
            }
        }
        self.externals = externals;
        self.labels = shortest_labels(self.by_module.keys().chain(self.externals.iter()));
    }
}

/// The shortest dot-suffix that names each module uniquely among `all`.
fn shortest_labels<'a>(all: impl Iterator<Item = &'a String>) -> HashMap<String, String> {
    let names: Vec<&String> = all.collect();
    let mut suffixes: BTreeMap<String, usize> = BTreeMap::new();
    for n in &names {
        let parts: Vec<&str> = n.split('.').collect();
        for k in 1..=parts.len() {
            *suffixes.entry(parts[parts.len() - k..].join(".")).or_default() += 1;
        }
    }
    names
        .into_iter()
        .map(|n| {
            let parts: Vec<&str> = n.split('.').collect();
            let label = (1..=parts.len())
                .map(|k| parts[parts.len() - k..].join("."))
                .find(|s| suffixes.get(s) == Some(&1))
                .unwrap_or_else(|| n.clone());
            (n.clone(), label)
        })
        .collect()
}

/// `(path, rel)` of each file to read.
type Sources = Vec<(String, String)>;

/// The files the model reads: Elixir, split into the app and its tests.
fn sources(root: &Path) -> (Sources, Sources) {
    walk(root)
        .into_iter()
        .filter(|f| is_elixir(Path::new(&f.path)))
        .map(|f| (f.path, f.rel))
        .partition(|(_, rel)| !crate::index::is_test(rel))
}

fn stamp(path: &str) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp { mtime: meta.modified().ok(), size: meta.len() })
}

fn read_entry(path: &str, rel: &str) -> FileEntry {
    let stamp = stamp(path);
    let mut entry = FileEntry {
        path: path.to_string(),
        rel: rel.to_string(),
        stamp,
        modules: Vec::new(),
        lines: 0,
        partial: false,
        skipped: false,
        tests: Vec::new(),
    };
    if stamp.is_none_or(|s| s.size > MAX_BYTES) {
        entry.skipped = true;
        return entry;
    }
    let Ok(src) = std::fs::read_to_string(path) else {
        entry.skipped = true;
        return entry;
    };
    entry.lines = src.lines().count();
    if crate::index::is_test(rel) {
        entry.tests = elixir::test_facts(&src);
        return entry;
    }
    match elixir::parse_checked(&src) {
        Ok((outline, partial)) => {
            entry.modules = outline.modules;
            entry.partial = partial;
        }
        Err(_) => entry.skipped = true,
    }
    entry
}

/// Parse a list of files across every core. `progress(done, total)` is called
/// from the workers, every few files and once at the end.
fn parse_all(list: &[(String, String)], progress: &(dyn Fn(usize, usize) + Sync)) -> Vec<FileEntry> {
    let total = list.len();
    if total == 0 {
        progress(0, 0);
        return Vec::new();
    }
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(total).max(1);
    let chunk = total.div_ceil(workers);
    let done = AtomicUsize::new(0);
    let mut out: Vec<FileEntry> = Vec::with_capacity(total);
    std::thread::scope(|scope| {
        let handles: Vec<_> = list
            .chunks(chunk)
            .map(|part| {
                let done = &done;
                scope.spawn(move || {
                    part.iter()
                        .map(|(path, rel)| {
                            let e = read_entry(path, rel);
                            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                            if n.is_multiple_of(16) || n == total {
                                progress(n, total);
                            }
                            e
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            out.extend(h.join().unwrap_or_default());
        }
    });
    out
}

/// Read and parse a whole project.
pub fn build(root: &Path, generation: u64, progress: &(dyn Fn(usize, usize) + Sync)) -> ProjectModel {
    let started = Instant::now();
    let (app, tests) = sources(root);
    let files = parse_all(&app, progress);
    // Tests after the app: queries about the design need only the app, and the
    // band's progress counts the files that decide when queries can run.
    let tests = parse_all(&tests, &|_, _| {});
    let mut model = ProjectModel {
        root: root.to_string_lossy().to_string(),
        generation,
        files,
        tests,
        ..Default::default()
    };
    model.index();
    model.ms = started.elapsed().as_millis();
    model
}

/// What a refresh found, by relative path.
#[derive(Debug, Default)]
pub struct Changes {
    pub reread: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.reread.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
}

/// Bring a model up to date with the disk: stat everything, re-parse only what
/// changed, drop what is gone, add what is new. `None` when nothing changed —
/// the common case, coming back to the window without having edited anything.
pub fn refresh(old: &ProjectModel, generation: u64) -> Option<(ProjectModel, Changes)> {
    let started = Instant::now();
    let root = Path::new(&old.root);
    let (app, tests) = sources(root);
    let mut changes = Changes::default();
    let files = diff(&old.files, &app, &mut changes);
    let tests = diff(&old.tests, &tests, &mut changes);
    if changes.is_empty() {
        return None;
    }
    let mut model = ProjectModel {
        root: old.root.clone(),
        generation,
        files,
        tests,
        ..Default::default()
    };
    model.index();
    model.ms = started.elapsed().as_millis();
    Some((model, changes))
}

/// One list brought up to date: the unchanged kept, the changed and new parsed.
fn diff(old: &[FileEntry], list: &[(String, String)], changes: &mut Changes) -> Vec<FileEntry> {
    let previous: HashMap<&str, &FileEntry> = old.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut keep = Vec::new();
    let mut todo = Vec::new();
    for (path, rel) in list {
        match previous.get(path.as_str()) {
            Some(prev) if prev.stamp.is_some() && prev.stamp == stamp(path) => keep.push((*prev).clone()),
            Some(_) => {
                changes.reread.push(rel.clone());
                todo.push((path.clone(), rel.clone()));
            }
            None => {
                changes.added.push(rel.clone());
                todo.push((path.clone(), rel.clone()));
            }
        }
    }
    let now: BTreeSet<&str> = list.iter().map(|(p, _)| p.as_str()).collect();
    changes.removed.extend(old.iter().filter(|f| !now.contains(f.path.as_str())).map(|f| f.rel.clone()));
    keep.extend(parse_all(&todo, &|_, _| {}));
    keep
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    pub fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
    }

    /// A scratch copy of `shop`, optionally with `shop_changed` laid over it.
    pub fn shop(changed: bool) -> (tempdir::Dir, ProjectModel) {
        shop_with(if changed { &["shop_changed"] } else { &[] })
    }

    /// `shop` with overlays laid over it, in order.
    pub fn shop_with(overlays: &[&str]) -> (tempdir::Dir, ProjectModel) {
        let dir = tempdir::Dir::new();
        copy_tree(&fixture("shop"), dir.path());
        for o in overlays {
            copy_tree(&fixture(o), dir.path());
        }
        let m = build(dir.path(), 1, &|_, _| {});
        (dir, m)
    }

    pub fn copy_tree(from: &Path, to: &Path) {
        for entry in walkdir(from) {
            let rel = entry.strip_prefix(from).unwrap();
            let dest = to.join(rel);
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::copy(&entry, &dest).unwrap();
        }
    }

    fn walkdir(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walkdir(&p));
            } else {
                out.push(p);
            }
        }
        out
    }

    /// A temporary directory removed on drop — no dependency for one helper.
    pub mod tempdir {
        use std::path::{Path, PathBuf};
        use std::sync::atomic::{AtomicU32, Ordering};

        pub struct Dir(PathBuf);
        static N: AtomicU32 = AtomicU32::new(0);

        impl Dir {
            pub fn new() -> Self {
                let p = std::env::temp_dir().join(format!(
                    "glooming-model-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::Relaxed)
                ));
                let _ = std::fs::remove_dir_all(&p);
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
            pub fn path(&self) -> &Path {
                &self.0
            }
        }

        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn builds_every_module_of_the_shop() {
        let (_d, m) = shop(false);
        assert_eq!(m.files.len(), 16);
        assert!(m.in_project("MyApp.Billing") && m.in_project("MyAppWeb.InvoiceController"));
        assert!(m.externals.contains("Oban.Worker") && m.externals.contains("Ecto.Query"));
        assert_eq!(m.label("MyApp.Billing"), "Billing");
        // `Repo` is not unique once `Ecto.Repo` is in view.
        assert_eq!(m.label("MyApp.Repo"), "MyApp.Repo");
        assert!(m.namespaces.contains("MyApp.Workers"));
        assert_eq!(m.partial() + m.skipped(), 0);
    }

    #[test]
    fn progress_reaches_the_total() {
        let dir = tempdir::Dir::new();
        copy_tree(&fixture("shop"), dir.path());
        let last = std::sync::Mutex::new((0, 0));
        build(dir.path(), 1, &|d, t| {
            let mut l = last.lock().unwrap();
            if d >= l.0 {
                *l = (d, t);
            }
        });
        assert_eq!(*last.lock().unwrap(), (16, 16));
    }

    #[test]
    fn a_refresh_rereads_exactly_what_changed() {
        let (dir, m) = shop(false);
        assert!(refresh(&m, 2).is_none(), "nothing changed, nothing to do");
        // mtime granularity: make the edit unmistakable by size as well.
        std::thread::sleep(std::time::Duration::from_millis(20));
        copy_tree(&fixture("shop_changed"), dir.path());
        let (m2, changes) = refresh(&m, 2).expect("changed");
        let mut reread = changes.reread.clone();
        reread.sort();
        assert_eq!(reread, vec!["lib/my_app/billing.ex", "lib/my_app_web/controllers/invoice_controller.ex"]);
        assert_eq!(changes.added, vec!["lib/my_app/admin/refunds.ex"]);
        assert!(changes.removed.is_empty());
        assert_eq!(m2.files.len(), 17);
        assert_eq!(m2.generation, 2);

        std::fs::remove_file(dir.path().join("lib/my_app/admin/refunds.ex")).unwrap();
        let (m3, changes) = refresh(&m2, 3).expect("a file went");
        assert_eq!(changes.removed, vec!["lib/my_app/admin/refunds.ex"]);
        assert!(!m3.in_project("MyApp.Admin.Refunds"));
    }

    #[test]
    fn tests_are_read_apart_with_what_they_call() {
        let (_d, m) = shop(false);
        let names: Vec<String> = m.all_tests().map(|(f, t)| format!("{} {:?} {} @{}", f.rel, t.describe, t.name, t.line)).collect();
        assert_eq!(
            names,
            vec![
                "test/my_app/billing_test.exs Some(\"charge/2\") captures and marks the invoice paid @11",
                "test/my_app/billing_test.exs Some(\"charge/2\") a declined card returns its reason @15",
                "test/my_app/billing_test.exs None an invoice starts unpaid @20",
                "test/my_app/checkout_test.exs None completes an order @5",
            ]
        );
        let (_, first) = m.all_tests().next().unwrap();
        assert!(first.calls.iter().any(|c| c.module == "MyApp.Billing" && c.fun == "charge" && c.arity == 2));
        // `build_invoice()` from the setup is followed and holds no call into the app.
        assert!(first.calls.iter().all(|c| c.module != "MyApp.BillingTest"));
    }

    #[test]
    fn sizes_count_every_clause() {
        let (_d, m) = shop(false);
        let decode = m.fns["MyApp.Gateway"].iter().find(|f| f.name == "decode").unwrap();
        assert_eq!((decode.size, decode.clauses), (3, 3));
    }

    #[test]
    fn tests_are_not_part_of_the_design() {
        let (dir, _) = shop(false);
        std::fs::create_dir_all(dir.path().join("test")).unwrap();
        std::fs::write(
            dir.path().join("test/billing_test.exs"),
            "defmodule MyApp.BillingTest do\n  use ExUnit.Case\n  test \"x\", do: MyApp.Billing.charge(1, 2)\nend\n",
        )
        .unwrap();
        let m = build(dir.path(), 1, &|_, _| {});
        assert!(!m.in_project("MyApp.BillingTest"));
    }
}
