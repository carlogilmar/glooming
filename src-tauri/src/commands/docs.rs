//! Gloom CRUD, and taking a note out of the app. Thin wrappers — the logic
//! lives in `db::docs`.

use crate::commands::files::normalize_path;
use crate::commands::AppState;
use crate::db::models::{Doc, DocSummary, Kind};
use crate::db::docs as docs_db;
use crate::error::{AppError, AppResult};
use std::path::Path;
use tauri::State;

/// What a new gloom starts as: one line saying what the page is for.
///
/// Found again *structurally* by the frontend — the last paragraph, nothing but
/// emphasis — so the arrival nudge points at it, and the moment you type a word
/// it stops matching. Nothing has to remember whether a gloom is "fresh".
pub const INVITATION: &str = "_The code is on the left — write what you make of it here. \
Press `/` while editing to reference the module on screen, or type any full name like \
`MyApp.Billing.charge/2`; once your prose names one, `▷ Gloom` will walk the code in \
the order you wrote it._\n";

/// What a new diagram starts as: a canvas with nothing on it. Its empty state
/// is drawn by the frontend, so there is no invitation to store.
pub const EMPTY_DIAGRAM: &str = r#"{"nodes":[],"edges":[]}"#;

/// The content a new gloom of each kind starts with.
fn empty_of(kind: Kind) -> (&'static str, Option<&'static str>) {
    match kind {
        Kind::Text => (INVITATION, None),
        Kind::Diagram => ("", Some(EMPTY_DIAGRAM)),
    }
}

fn parse_kind(kind: Option<&str>) -> AppResult<Kind> {
    match kind {
        None => Ok(Kind::Text),
        Some(k) => Kind::parse(k).ok_or_else(|| AppError::BadInput(format!("no such gloom type: {k}"))),
    }
}

/// Whether a gloom still holds only what it was created with — so changing its
/// type would lose nothing. A text gloom is untouched while it is the
/// invitation (or blank); a diagram, while it has no nodes. A canvas that cannot
/// be read is NOT untouched: refusing is the safe answer to "may I throw this
/// away?" when the honest answer is "I cannot tell".
pub fn is_untouched(doc: &Doc) -> bool {
    match Kind::parse(&doc.kind) {
        Some(Kind::Text) => {
            let md = doc.markdown.trim();
            md.is_empty() || md == INVITATION.trim()
        }
        Some(Kind::Diagram) => match doc.diagram.as_deref() {
            None => true,
            Some(json) => serde_json::from_str::<serde_json::Value>(json)
                .ok()
                .and_then(|v| v.get("nodes").and_then(|n| n.as_array()).map(|n| n.is_empty()))
                .unwrap_or(false),
        },
        None => false,
    }
}

/// Start a gloom in a project, with its name and its type. A name is required:
/// it is what the Hub lists, and "Unnamed gloom" in a table of contents is an
/// entry that says nothing. It was optional once, on the argument that asking
/// before you have read anything asks too early — in use, unnamed glooms piled
/// up instead. The type defaults to text, which is every gloom from before types.
#[tauri::command]
pub async fn create_doc(
    state: State<'_, AppState>,
    project_id: i64,
    title: String,
    kind: Option<String>,
) -> AppResult<Doc> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::BadInput("a gloom needs a name".into()));
    }
    let kind = parse_kind(kind.as_deref())?;
    crate::db::projects::get(&state.pool, project_id).await?;
    let (markdown, diagram) = empty_of(kind);
    docs_db::create_kind(&state.pool, project_id, title, kind, markdown, diagram).await
}

#[tauri::command]
pub async fn save_doc(
    state: State<'_, AppState>,
    id: i64,
    markdown: Option<String>,
    diagram: Option<String>,
    title: Option<String>,
    label: Option<String>,
) -> AppResult<Doc> {
    docs_db::update_with(
        &state.pool,
        id,
        markdown.as_deref(),
        diagram.as_deref(),
        title.as_deref(),
        label.as_deref(),
    )
    .await
}

/// "Rather draw it?" — change a gloom's type, but only while it is untouched.
/// Once it holds a written word or a placed node, its type is what you made,
/// and switching would throw that away. The rule lives here, not in the UI that
/// offers the switch, so no path round it can lose a note.
#[tauri::command]
pub async fn set_doc_kind(state: State<'_, AppState>, id: i64, kind: String) -> AppResult<Doc> {
    let kind = parse_kind(Some(&kind))?;
    let doc = docs_db::get(&state.pool, id).await?;
    if doc.kind == kind.as_str() {
        return Ok(doc);
    }
    if !is_untouched(&doc) {
        return Err(AppError::BadInput(
            "this gloom has content now; its type can only change while it is empty".into(),
        ));
    }
    let (markdown, diagram) = empty_of(kind);
    docs_db::set_kind(&state.pool, id, kind, markdown, diagram).await
}

#[tauri::command]
pub async fn load_doc(state: State<'_, AppState>, id: i64) -> AppResult<Doc> {
    docs_db::get(&state.pool, id).await
}

#[tauri::command]
pub async fn list_docs(
    state: State<'_, AppState>,
    project_id: i64,
    query: Option<String>,
    limit: Option<i64>,
) -> AppResult<Vec<DocSummary>> {
    docs_db::list(&state.pool, project_id, query.as_deref(), limit.unwrap_or(200)).await
}

#[tauri::command]
pub async fn delete_doc(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    docs_db::delete(&state.pool, id).await
}

/// Write a note's markdown to a path the user picked in the save dialog.
///
/// A single-purpose command rather than `tauri-plugin-fs`, deliberately. The
/// plugin would put a general "write files" capability into the app — with a
/// scope to get wrong — to serve one gesture whose destination the user has
/// already named in a native dialog. This writes that text to that path and can
/// do nothing else.
///
/// It is also the only place lgtm writes anything outside its own database. The
/// rule it does not break: **it never writes into a repository it read from.**
/// The path comes from the dialog, the content is the note, and no source file
/// is touched.
#[tauri::command]
pub fn export_note(path: String, markdown: String) -> AppResult<String> {
    let path = normalize_path(&path);
    let p = Path::new(&path);

    // A missing parent is the one failure worth naming: the dialog can return a
    // path under a directory that has since gone, and `io error: No such file or
    // directory` does not say which part is missing.
    if let Some(dir) = p.parent() {
        if !dir.as_os_str().is_empty() && !dir.exists() {
            return Err(crate::error::AppError::BadInput(format!(
                "{} does not exist",
                dir.display()
            )));
        }
    }

    std::fs::write(p, markdown)?;
    Ok(path)
}

#[cfg(test)]
mod kind_tests {
    use super::*;

    fn doc(kind: &str, markdown: &str, diagram: Option<&str>) -> Doc {
        Doc {
            id: 1,
            project_id: 1,
            title: "x".into(),
            label: None,
            markdown: markdown.into(),
            created_at: String::new(),
            updated_at: String::new(),
            topic_id: None,
            position: 0,
            kind: kind.into(),
            diagram: diagram.map(Into::into),
        }
    }

    #[test]
    fn a_text_gloom_is_untouched_while_it_is_the_invitation() {
        assert!(is_untouched(&doc("text", INVITATION, None)));
        assert!(is_untouched(&doc("text", "  \n", None)));
        assert!(!is_untouched(&doc("text", "Billing charges once.", None)));
    }

    #[test]
    fn a_diagram_is_untouched_while_it_has_no_nodes() {
        assert!(is_untouched(&doc("diagram", "", Some(EMPTY_DIAGRAM))));
        // Edges cannot exist without nodes, but a note is a node: one note is content.
        assert!(!is_untouched(&doc("diagram", "", Some(r#"{"nodes":[{"id":"a","kind":"note"}],"edges":[]}"#))));
    }

    /// "I cannot read it" must never be taken for "there is nothing in it".
    #[test]
    fn an_unreadable_canvas_is_not_untouched() {
        assert!(!is_untouched(&doc("diagram", "", Some("{not json"))));
        assert!(!is_untouched(&doc("mystery", "", None)));
    }

    #[test]
    fn an_unknown_type_is_refused() {
        assert!(parse_kind(Some("slides")).is_err());
        assert_eq!(parse_kind(None).unwrap(), Kind::Text);
    }
}

#[cfg(test)]
mod export_tests {
    use super::export_note;

    #[test]
    fn writes_the_markdown_verbatim() {
        let dir = std::env::temp_dir().join(format!("lgtm-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("accounts.md");

        // Exactly what is in the note, byte for byte. The whole point of the
        // markdown being the data is that it travels unchanged — no front
        // matter, no generated title, nothing added on the way out.
        let md = "Then `MyApp.Billing.charge/2` builds the invoice.\n\n- one\n- two\n";
        let out = export_note(file.to_string_lossy().into(), md.into()).expect("writes");

        assert_eq!(std::fs::read_to_string(&out).expect("reads"), md);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_missing_directory_says_which_one() {
        let missing = std::env::temp_dir().join("lgtm-no-such-dir-9f3a").join("x.md");
        let err = export_note(missing.to_string_lossy().into(), "x".into())
            .expect_err("refuses");
        let msg = err.to_string();
        assert!(msg.contains("lgtm-no-such-dir-9f3a"), "got: {msg}");
        assert!(msg.contains("does not exist"), "got: {msg}");
    }

    /// Overwriting is the dialog's decision, not ours: the user has already been
    /// asked, and refusing here would make "save again" fail.
    #[test]
    fn writing_twice_replaces_the_file() {
        let dir = std::env::temp_dir().join(format!("lgtm-export2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("note.md");
        let p: String = file.to_string_lossy().into();

        export_note(p.clone(), "first".into()).expect("writes");
        export_note(p.clone(), "second".into()).expect("writes again");
        assert_eq!(std::fs::read_to_string(&file).expect("reads"), "second");
        std::fs::remove_dir_all(&dir).ok();
    }
}
