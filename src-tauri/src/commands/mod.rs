pub mod docs;
pub mod hub;
pub mod files;
pub mod projects;
pub mod query;

use crate::model::ProjectModel;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub pool: SqlitePool,
    pub models: Arc<Models>,
}

/// Every open project's model, by path, and the newest generation asked for —
/// so a build that finishes after a newer one started is thrown away rather
/// than answering from a mix of versions.
#[derive(Default)]
pub struct Models {
    map: Mutex<HashMap<String, Arc<ProjectModel>>>,
    latest: Mutex<HashMap<String, u64>>,
    counter: AtomicU64,
}
