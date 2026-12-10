//! Gloom persistence. Plain sqlx; the commands layer stays thin.

use super::models::{Doc, DocSummary, Kind};
use crate::error::{AppError, AppResult};
use sqlx::SqlitePool;

const SUMMARY_COLS: &str = "id, project_id, title, label, kind, created_at, updated_at";

pub fn now() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// A text gloom. Most callers — and every test written before diagrams — mean
/// this one.
pub async fn create(
    pool: &SqlitePool,
    project_id: i64,
    title: &str,
    markdown: &str,
) -> AppResult<Doc> {
    create_kind(pool, project_id, title, Kind::Text, markdown, None).await
}

pub async fn create_kind(
    pool: &SqlitePool,
    project_id: i64,
    title: &str,
    kind: Kind,
    markdown: &str,
    diagram: Option<&str>,
) -> AppResult<Doc> {
    let ts = now();
    // A new gloom lands at the top of Unsorted: it has no place yet, and the
    // top is where you will look for the one you just started.
    let id = sqlx::query(
        "INSERT INTO docs (project_id, title, kind, markdown, diagram, created_at, updated_at, position)
         VALUES (?, ?, ?, ?, ?, ?, ?,
                 (SELECT COALESCE(MIN(position), 0) - 1 FROM docs
                   WHERE project_id = ? AND topic_id IS NULL))",
    )
    .bind(project_id)
    .bind(title)
    .bind(kind.as_str())
    .bind(markdown)
    .bind(diagram)
    .bind(&ts)
    .bind(&ts)
    .bind(project_id)
    .execute(pool)
    .await?
    .last_insert_rowid();

    get(pool, id).await
}

pub async fn get(pool: &SqlitePool, id: i64) -> AppResult<Doc> {
    sqlx::query_as::<_, Doc>("SELECT * FROM docs WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("gloom {id}")))
}

/// Partial update — only the fields actually supplied are touched, so autosave
/// can send just the markdown without clobbering a title edit.
pub async fn update(
    pool: &SqlitePool,
    id: i64,
    markdown: Option<&str>,
    title: Option<&str>,
    label: Option<&str>,
) -> AppResult<Doc> {
    update_with(pool, id, markdown, None, title, label).await
}

/// `update`, with the diagram as one more optional field.
pub async fn update_with(
    pool: &SqlitePool,
    id: i64,
    markdown: Option<&str>,
    diagram: Option<&str>,
    title: Option<&str>,
    label: Option<&str>,
) -> AppResult<Doc> {
    sqlx::query(
        "UPDATE docs
            SET markdown   = COALESCE(?, markdown),
                diagram    = COALESCE(?, diagram),
                title      = COALESCE(?, title),
                label      = COALESCE(?, label),
                updated_at = ?
          WHERE id = ?",
    )
    .bind(markdown)
    .bind(diagram)
    .bind(title)
    .bind(label)
    .bind(now())
    .bind(id)
    .execute(pool)
    .await?;

    get(pool, id).await
}

/// Change what a gloom is, replacing its content with the new type's empty
/// state. Whether it is safe to — that nothing written would be lost — is the
/// caller's question (`commands::docs::is_untouched`); this only does it.
pub async fn set_kind(
    pool: &SqlitePool,
    id: i64,
    kind: Kind,
    markdown: &str,
    diagram: Option<&str>,
) -> AppResult<Doc> {
    sqlx::query("UPDATE docs SET kind = ?, markdown = ?, diagram = ?, updated_at = ? WHERE id = ?")
        .bind(kind.as_str())
        .bind(markdown)
        .bind(diagram)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    get(pool, id).await
}

pub async fn delete(pool: &SqlitePool, id: i64) -> AppResult<()> {
    sqlx::query("DELETE FROM docs WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Every gloom in a project, in Hub order: by place, then newest first among
/// equals. The frontend groups them by topic; Recent re-sorts by `updated_at`.
pub async fn in_project(pool: &SqlitePool, project_id: i64) -> AppResult<Vec<Doc>> {
    Ok(sqlx::query_as::<_, Doc>(
        "SELECT * FROM docs WHERE project_id = ? ORDER BY position, updated_at DESC",
    )
    .bind(project_id)
    .fetch_all(pool)
    .await?)
}

/// A project's glooms, most recently touched first. `query` matches the name
/// and the tags — a tag you cannot search by is decoration — and the prose,
/// because "the one where I worked out the retry" is usually remembered by what
/// it says rather than what it is called. A diagram's words are in its JSON, so
/// that is searched too.
pub async fn list(
    pool: &SqlitePool,
    project_id: i64,
    query: Option<&str>,
    limit: i64,
) -> AppResult<Vec<DocSummary>> {
    match query.map(str::trim).filter(|q| !q.is_empty()) {
        Some(q) => {
            let like = format!("%{q}%");
            let sql = format!(
                "SELECT {SUMMARY_COLS} FROM docs
                  WHERE project_id = ?
                    AND (title LIKE ? OR COALESCE(label, '') LIKE ? OR markdown LIKE ?
                         OR COALESCE(diagram, '') LIKE ?)
                  ORDER BY updated_at DESC LIMIT ?"
            );
            Ok(sqlx::query_as::<_, DocSummary>(&sql)
                .bind(project_id)
                .bind(&like)
                .bind(&like)
                .bind(&like)
                .bind(&like)
                .bind(limit)
                .fetch_all(pool)
                .await?)
        }
        None => {
            let sql = format!(
                "SELECT {SUMMARY_COLS} FROM docs WHERE project_id = ?
                  ORDER BY updated_at DESC LIMIT ?"
            );
            Ok(sqlx::query_as::<_, DocSummary>(&sql)
                .bind(project_id)
                .bind(limit)
                .fetch_all(pool)
                .await?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{projects, test_pool};

    async fn project(pool: &SqlitePool, path: &str) -> i64 {
        projects::touch(pool, path, "app").await.expect("project").id
    }

    #[tokio::test]
    async fn creates_and_reads_back() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        let doc = create(&pool, p, "How billing works", "prose").await.unwrap();
        assert_eq!(doc.title, "How billing works");
        assert_eq!(doc.project_id, p);
        assert_eq!(get(&pool, doc.id).await.unwrap().markdown, "prose");
    }

    #[tokio::test]
    async fn update_leaves_untouched_fields_alone() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        let doc = create(&pool, p, "Billing", "# hi").await.unwrap();

        let updated = update(&pool, doc.id, Some("# new"), None, None).await.unwrap();
        assert_eq!(updated.markdown, "# new");
        assert_eq!(updated.title, "Billing", "title must survive");
    }

    /// A project's glooms are its own: two codebases never share a sidebar.
    #[tokio::test]
    async fn a_project_lists_only_its_own_glooms() {
        let pool = test_pool().await;
        let a = project(&pool, "/code/a").await;
        let b = project(&pool, "/code/b").await;
        create(&pool, a, "In A", "").await.unwrap();
        create(&pool, b, "In B", "").await.unwrap();

        let found = list(&pool, a, None, 50).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "In A");
    }

    /// Tags live in `label` as a comma-separated list, and are searched — a tag
    /// you cannot find by is a decoration. So is the prose itself.
    #[tokio::test]
    async fn search_matches_the_name_the_tags_and_the_prose() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        let id = create(&pool, p, "Ingest", "the retry has no backoff").await.unwrap().id;
        create(&pool, p, "Billing", "").await.unwrap();
        update(&pool, id, None, None, Some("perf, weather")).await.unwrap();

        assert_eq!(list(&pool, p, Some("Ingest"), 10).await.unwrap().len(), 1);
        assert_eq!(list(&pool, p, Some("weather"), 10).await.unwrap().len(), 1);
        assert_eq!(list(&pool, p, Some("backoff"), 10).await.unwrap().len(), 1);
        assert!(list(&pool, p, Some("nothing-like-this"), 10).await.unwrap().is_empty());
    }

    /// Every gloom written before types existed is text, with no canvas.
    #[tokio::test]
    async fn a_gloom_is_text_unless_made_a_diagram() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        let doc = create(&pool, p, "Billing", "prose").await.unwrap();
        assert_eq!(doc.kind, "text");
        assert_eq!(doc.diagram, None);

        let d = create_kind(&pool, p, "Flow", Kind::Diagram, "", Some(r#"{"nodes":[],"edges":[]}"#))
            .await
            .unwrap();
        assert_eq!(d.kind, "diagram");
        assert!(d.diagram.unwrap().contains("nodes"));
    }

    /// Autosaving a canvas must not touch the name, and saving the name must not
    /// touch the canvas — the same rule the markdown already follows.
    #[tokio::test]
    async fn saving_a_diagram_leaves_the_rest_alone() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        let d = create_kind(&pool, p, "Flow", Kind::Diagram, "", Some("{}")).await.unwrap();

        let saved = update_with(&pool, d.id, None, Some(r#"{"nodes":[1]}"#), None, None).await.unwrap();
        assert_eq!(saved.diagram.as_deref(), Some(r#"{"nodes":[1]}"#));
        assert_eq!(saved.title, "Flow");

        let renamed = update(&pool, d.id, None, Some("Charging"), None).await.unwrap();
        assert_eq!(renamed.diagram.as_deref(), Some(r#"{"nodes":[1]}"#), "the canvas must survive a rename");
    }

    #[tokio::test]
    async fn a_diagram_is_found_by_the_words_on_it() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        create_kind(&pool, p, "Flow", Kind::Diagram, "", Some(r#"{"nodes":[{"text":"the retry has no backoff"}]}"#))
            .await
            .unwrap();
        let found = list(&pool, p, Some("backoff"), 10).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, "diagram");
    }

    #[tokio::test]
    async fn set_kind_replaces_the_content() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        let doc = create(&pool, p, "Billing", "invitation").await.unwrap();
        let d = set_kind(&pool, doc.id, Kind::Diagram, "", Some("{}")).await.unwrap();
        assert_eq!((d.kind.as_str(), d.markdown.as_str(), d.diagram.as_deref()), ("diagram", "", Some("{}")));
        let t = set_kind(&pool, doc.id, Kind::Text, "again", None).await.unwrap();
        assert_eq!((t.kind.as_str(), t.diagram), ("text", None));
    }

    /// Saving into a gloom that has been deleted must fail loudly.
    ///
    /// It is why the library tells the shell what it deleted: leaving the gloom
    /// open means the next autosave lands here, and the error surfaces seconds
    /// later with nothing on screen to connect it to the delete.
    #[tokio::test]
    async fn saving_to_a_deleted_doc_is_an_error_not_a_silent_no_op() {
        let pool = test_pool().await;
        let p = project(&pool, "/code/app").await;
        let doc = create(&pool, p, "Billing", "").await.unwrap();
        delete(&pool, doc.id).await.unwrap();

        assert!(
            update(&pool, doc.id, Some("# written after the delete"), None, None)
                .await
                .is_err(),
            "an UPDATE matching no rows must not report success"
        );
    }
}
