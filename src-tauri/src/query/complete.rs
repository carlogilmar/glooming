//! What the editor asks on every keystroke: how to colour each token, and what
//! fits where the caret is.
//!
//! Offsets are UTF-16 units, the editor's own; everything inside is bytes.

use super::{byte_at, kind_of, resolve_module, resolve_ref, resolve_scope, source, step, utf16_at, Kind, SOURCES, STEPS};
use crate::model::ProjectModel;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    pub start: usize,
    pub end: usize,
    /// `pipe`, `str`, `ref`, `step`.
    pub kind: &'static str,
    /// A name or step this project does not know — underlined.
    pub bad: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Option_ {
    pub head: String,
    pub label: String,
    pub insert: String,
    pub hint: String,
    /// What it gives, shown on the right.
    pub ty: Option<String>,
    /// Open the menu again after taking this — a name is followed by a step.
    pub reopen: bool,
    /// Leave the caret this many units before the end of the insert.
    pub back: usize,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub tokens: Vec<Token>,
    /// Where an accepted option replaces from, to the caret.
    pub start: usize,
    pub options: Vec<Option_>,
    /// The kind flowing at the caret, for the `?` card.
    pub kind: Option<Kind>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Colour the query. Names resolve as the run would; a name inside `within(…)`
/// is a part of the app, and a step's name is checked against the table (the
/// first segment's against the whole-project sources).
pub fn tokens(m: &ProjectModel, text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|c| c.1);
    let byte = |i: usize| chars.get(i).map_or(text.len(), |c| c.0);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        if c == '|' && at(i + 1) == Some('>') {
            out.push(Token { start: utf16_at(text, byte(i)), end: utf16_at(text, byte(i + 2)), kind: "pipe", bad: false });
            i += 2;
        } else if c == '"' {
            let s = i;
            i += 1;
            while i < chars.len() && chars[i].1 != '"' {
                if chars[i].1 == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            out.push(Token { start: utf16_at(text, byte(s)), end: utf16_at(text, byte(i)), kind: "str", bad: false });
        } else if c.is_ascii_uppercase() && (i == 0 || !is_word(chars[i - 1].1)) {
            // A name: Mod(.Mod)*(.fun)?(/n)?
            let s = i;
            while i < chars.len() && (is_word(chars[i].1) || matches!(chars[i].1, '.' | '!' | '?' | '/' | '*')) {
                if chars[i].1 == '.' && !at(i + 1).is_some_and(|n| is_word(n) || n == '*') {
                    break;
                }
                i += 1;
            }
            let word = &text[byte(s)..byte(i)];
            let before = &text[..byte(s)];
            let in_within = before.trim_end().ends_with("within(");
            let bad = if in_within { resolve_scope(m, word).is_err() } else { resolve_ref(m, word).is_err() && super::namespace(m, word).is_none() };
            out.push(Token { start: utf16_at(text, byte(s)), end: utf16_at(text, byte(i)), kind: "ref", bad });
        } else if (c.is_ascii_lowercase() || c == '_') && (i == 0 || !is_word(chars[i - 1].1)) {
            let s = i;
            while i < chars.len() && (is_word(chars[i].1) || matches!(chars[i].1, '!' | '?')) {
                i += 1;
            }
            let mut j = i;
            while j < chars.len() && chars[j].1.is_whitespace() {
                j += 1;
            }
            if at(j) == Some('(') {
                let word = &text[byte(s)..byte(i)];
                let first = !text[..byte(s)].contains("|>");
                let known = if first { source(word).is_some() } else { step(word).is_some() };
                out.push(Token { start: utf16_at(text, byte(s)), end: utf16_at(text, byte(i)), kind: "step", bad: !known });
            }
        } else {
            i += 1;
        }
    }
    out
}

fn namespaces_matching<'a>(m: &'a ProjectModel, word: &str) -> Vec<&'a String> {
    let lw = word.to_lowercase();
    let mut v: Vec<&String> = m.namespaces.iter().filter(|n| n.to_lowercase().contains(&lw)).collect();
    v.sort_by_key(|n| (n.len(), (*n).clone()));
    v.truncate(8);
    v
}

/// What fits at the caret.
pub fn analyze(m: &ProjectModel, text: &str, cursor16: usize) -> Analysis {
    let cursor = byte_at(text, cursor16);
    let before = &text[..cursor];
    let word_start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c) || matches!(c, '.' | '!' | '?' | '/'))
        .last()
        .map_or(cursor, |(b, _)| b);
    let word = &before[word_start..];
    let head = &before[..word_start];
    let lw = word.to_lowercase();
    let mut options = Vec::new();
    let tail = head.trim_end();

    if tail.ends_with("within(") {
        for n in namespaces_matching(m, word) {
            let count = m.by_module.keys().filter(|k| *k == n || k.starts_with(&format!("{n}."))).count();
            options.push(Option_ {
                head: "A part of the app".into(),
                label: n.clone(),
                insert: format!("{n})"),
                hint: format!("{count} module{}", if count == 1 { "" } else { "s" }),
                ty: None,
                reopen: false,
                back: 0,
            });
        }
    } else if tail.ends_with("functions(") || tail.ends_with("modules(") {
        options.push(Option_ { head: "Narrow it".into(), label: "named: \"…\"".into(), insert: "named: \"\"".into(), hint: "by name; * is a wildcard".into(), ty: None, reopen: false, back: 1 });
    } else if tail.ends_with("called_by(") || tail.ends_with("reaches(") {
        options.push(Option_ { head: "Go further".into(), label: "depth: 3".into(), insert: "depth: 3".into(), hint: "follow this many hops".into(), ty: None, reopen: false, back: 0 });
    } else if let Some(upto) = tail.strip_suffix("|>") {
        let kind = kind_of(m, upto);
        for s in STEPS.iter().filter(|s| s.name.starts_with(&lw) && kind.is_none_or(|k| s.fits(k))) {
            let required = s.arg.is_some() && !s.optional;
            options.push(Option_ {
                head: kind.map_or("Steps".to_string(), |k| format!("Steps for {}", k.words())),
                label: format!("{}({})", s.name, if required { "…" } else { "" }),
                insert: if required { format!("{}(", s.name) } else { format!("{}()", s.name) },
                hint: s.doc.to_string(),
                ty: Some(format!("→ {}", kind.map_or(match s.gives {
                    super::Gives::Same => "same",
                    super::Gives::Kind(k) => k.short(),
                }, |k| s.gives_for(k).short()))),
                reopen: required,
                back: 0,
            });
        }
    } else if tail.is_empty() {
        // The start of a query: a module, then its functions after the dot.
        if let Some((modpart, funpart)) = word.rsplit_once('.') {
            if funpart.chars().all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit() || c == '!' || c == '?') {
                if let Ok(module) = resolve_module(m, modpart) {
                    for f in m.fns.get(&module).into_iter().flatten().filter(|f| f.name.starts_with(funpart)) {
                        let label = m.label(&module);
                        options.push(Option_ {
                            head: format!("Functions of {label}"),
                            label: format!("{label}.{}/{}", f.name, f.arity),
                            insert: format!("{module}.{}/{} |> ", f.name, f.arity),
                            hint: format!("L{}{}", f.line, if f.private { " · private" } else { "" }),
                            ty: Some("function".into()),
                            reopen: true,
                            back: 0,
                        });
                    }
                }
            }
        }
        if options.is_empty() {
            let mut names: Vec<(&String, bool)> = m
                .by_module
                .keys()
                .map(|n| (n, true))
                .chain(m.externals.iter().map(|n| (n, false)))
                .filter(|(n, _)| lw.is_empty() || n.to_lowercase().contains(&lw) || m.label(n).to_lowercase().starts_with(&lw))
                .collect();
            names.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.len().cmp(&b.0.len())).then(a.0.cmp(b.0)));
            for (n, mine) in names.into_iter().take(7) {
                options.push(Option_ {
                    head: "Modules".into(),
                    label: m.label(n),
                    insert: format!("{n} |> "),
                    hint: if mine { n.clone() } else { format!("{n} · outside the project") },
                    ty: Some("module".into()),
                    reopen: true,
                    back: 0,
                });
            }
            for s in SOURCES.iter().filter(|s| lw.is_empty() || s.name.starts_with(&lw)) {
                // Found by name — the caret lands between the quotes.
                options.push(Option_ {
                    head: "Find by name".into(),
                    label: format!("{}(named: \"…\")", s.name),
                    insert: format!("{}(named: \"\")", s.name),
                    hint: s.doc.into(),
                    ty: Some(s.gives.short().into()),
                    reopen: false,
                    back: 2,
                });
            }
        }
    }

    let kind_text = tail.strip_suffix("|>").unwrap_or(text);
    Analysis {
        tokens: tokens(m, text),
        start: utf16_at(text, word_start),
        options,
        kind: kind_of(m, kind_text),
    }
}
