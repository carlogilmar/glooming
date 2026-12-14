//! The project model and Gloom-lang, as commands. Thin: the work is in
//! `model.rs` and `query/`.
//!
//! Building and refreshing return at once and report through events, so opening
//! a project never waits on the parse: `model://progress`, then `model://ready`;
//! a refresh that found something says `model://changed`.

use crate::commands::{AppState, Models};
use crate::error::{AppError, AppResult};
use crate::model::{self, ProjectModel};
use crate::query::{self, complete, Answer, StepDoc};
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    path: String,
    done: usize,
    total: usize,
    generation: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Ready {
    path: String,
    files: usize,
    lines: usize,
    ms: u128,
    partial: u32,
    skipped: u32,
    generation: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    path: String,
    reread: Vec<String>,
    added: Vec<String>,
    removed: Vec<String>,
    files: usize,
    lines: usize,
    generation: u64,
}

fn ready(path: &str, m: &ProjectModel) -> Ready {
    Ready {
        path: path.to_string(),
        files: m.files.len(),
        lines: m.lines(),
        ms: m.ms,
        partial: m.partial(),
        skipped: m.skipped(),
        generation: m.generation,
    }
}

/// Read and parse every Elixir file in the project, in the background.
/// Returns the build's generation at once.
#[tauri::command]
pub async fn model_build(app: AppHandle, state: State<'_, AppState>, path: String) -> AppResult<u64> {
    if !Path::new(&path).is_dir() {
        return Err(AppError::NotFound(format!("no folder at {path}")));
    }
    let models = state.models.clone();
    let generation = models.claim(&path);
    tauri::async_runtime::spawn_blocking(move || {
        // Progress at most every 80ms — the band does not need every file.
        let last = std::sync::Mutex::new(Instant::now() - Duration::from_secs(1));
        let m = model::build(Path::new(&path), generation, &|done, total| {
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if done == total || l.elapsed() >= Duration::from_millis(80) {
                *l = Instant::now();
                let _ = app.emit("model://progress", Progress { path: path.clone(), done, total, generation });
            }
        });
        let payload = ready(&path, &m);
        // A newer build or refresh started meanwhile: this one is out of date.
        if models.store(&path, m) {
            let _ = app.emit("model://ready", payload);
        }
    });
    Ok(generation)
}

/// Bring the model up to date with the disk — the window came back.
/// Re-parses only what changed; with no model yet, builds one.
#[tauri::command]
pub async fn model_refresh(app: AppHandle, state: State<'_, AppState>, path: String) -> AppResult<u64> {
    let Some(old) = state.models.get(&path) else {
        return model_build(app, state, path).await;
    };
    let models = state.models.clone();
    let generation = models.claim(&path);
    tauri::async_runtime::spawn_blocking(move || {
        let Some((m, changes)) = model::refresh(&old, generation) else {
            models.release(&path, generation, &old);
            return;
        };
        let payload = Changed {
            path: path.clone(),
            reread: changes.reread,
            added: changes.added,
            removed: changes.removed,
            files: m.files.len(),
            lines: m.lines(),
            generation,
        };
        if models.store(&path, m) {
            let _ = app.emit("model://changed", payload);
        }
    });
    Ok(generation)
}

/// Run a query. `pending` while the project is still being read.
#[tauri::command]
pub async fn run_query(state: State<'_, AppState>, path: String, text: String) -> AppResult<Answer> {
    let Some(m) = state.models.get(&path) else {
        return Ok(Answer::pending());
    };
    Ok(tauri::async_runtime::spawn_blocking(move || query::run(&m, &text)).await.unwrap_or_else(|_| Answer::pending()))
}

/// The editor's every keystroke: colours, and what fits at the caret.
#[tauri::command]
pub async fn analyze_query(state: State<'_, AppState>, path: String, text: String, cursor: usize) -> AppResult<complete::Analysis> {
    Ok(match state.models.get(&path) {
        Some(m) => complete::analyze(&m, &text, cursor),
        None => complete::Analysis::default(),
    })
}

/// The steps, for the `?` card.
#[tauri::command]
pub fn gloom_lang() -> Vec<StepDoc> {
    query::docs()
}

impl Models {
    pub fn get(&self, path: &str) -> Option<Arc<ProjectModel>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).get(path).cloned()
    }

    /// The next generation for this project; anything older is stale from now on.
    fn claim(&self, path: &str) -> u64 {
        let g = self.counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        self.latest.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_string(), g);
        g
    }

    /// Keep a model only if it is still the newest asked for.
    fn store(&self, path: &str, m: ProjectModel) -> bool {
        let latest = self.latest.lock().unwrap_or_else(|e| e.into_inner()).get(path).copied();
        if latest != Some(m.generation) {
            return false;
        }
        self.map.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_string(), Arc::new(m));
        true
    }

    /// A refresh that found nothing: the old model is current again.
    fn release(&self, path: &str, generation: u64, old: &ProjectModel) {
        let mut latest = self.latest.lock().unwrap_or_else(|e| e.into_inner());
        if latest.get(path) == Some(&generation) {
            latest.insert(path.to_string(), old.generation);
        }
    }
}
