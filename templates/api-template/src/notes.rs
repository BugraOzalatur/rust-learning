//! The notes resource: model, validation, storage and handlers.

use crate::ApiError;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

/// A stored note.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Note {
    /// Server-assigned id.
    pub id: u64,
    /// 1–100 characters.
    pub title: String,
    /// Up to 10 000 characters.
    pub body: String,
}

/// Input for `POST /notes`. Unknown fields are rejected, so typos fail loudly.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewNote {
    /// Title.
    pub title: String,
    /// Body (optional).
    #[serde(default)]
    pub body: String,
}

impl NewNote {
    fn validate(&self) -> Result<(), ApiError> {
        let mut errs = Vec::new();
        let title_len = self.title.trim().chars().count();
        if !(1..=100).contains(&title_len) {
            errs.push(("title", "must be 1-100 characters".to_owned()));
        }
        if self.body.chars().count() > 10_000 {
            errs.push(("body", "must be at most 10000 characters".to_owned()));
        }
        if errs.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Validation(errs))
        }
    }
}

#[derive(Debug, Default)]
struct Store {
    next_id: u64,
    notes: BTreeMap<u64, Note>,
}

/// Shared state. The `std` lock is fine: it is never held across an `.await`.
/// Replace `Store` with a database pool in a real service.
#[derive(Debug, Clone, Default)]
pub struct AppState {
    store: Arc<RwLock<Store>>,
}

impl AppState {
    fn read(&self) -> Result<std::sync::RwLockReadGuard<'_, Store>, ApiError> {
        self.store
            .read()
            .map_err(|_| ApiError::Internal("store lock poisoned".into()))
    }
    fn write(&self) -> Result<std::sync::RwLockWriteGuard<'_, Store>, ApiError> {
        self.store
            .write()
            .map_err(|_| ApiError::Internal("store lock poisoned".into()))
    }
}

/// Pagination parameters with safe defaults and bounds.
#[derive(Debug, Deserialize)]
pub(crate) struct Page {
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

fn default_limit() -> usize {
    20
}

pub(crate) async fn create(
    State(state): State<AppState>,
    body: Result<Json<NewNote>, JsonRejection>,
) -> Result<(StatusCode, Json<Note>), ApiError> {
    let Json(input) = body?;
    input.validate()?;
    let mut store = state.write()?;
    store.next_id += 1;
    let note = Note {
        id: store.next_id,
        title: input.title.trim().to_owned(),
        body: input.body,
    };
    store.notes.insert(note.id, note.clone());
    Ok((StatusCode::CREATED, Json(note)))
}

pub(crate) async fn list(
    State(state): State<AppState>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Note>>, ApiError> {
    let limit = page.limit.min(100); // never let a client ask for everything
    let store = state.read()?;
    Ok(Json(
        store
            .notes
            .values()
            .skip(page.offset)
            .take(limit)
            .cloned()
            .collect(),
    ))
}

pub(crate) async fn get_one(
    State(state): State<AppState>,
    Path(id): Path<u64>,
) -> Result<Json<Note>, ApiError> {
    state
        .read()?
        .notes
        .get(&id)
        .cloned()
        .map(Json)
        .ok_or(ApiError::NotFound)
}

pub(crate) async fn delete(
    State(state): State<AppState>,
    Path(id): Path<u64>,
) -> Result<StatusCode, ApiError> {
    state
        .write()?
        .notes
        .remove(&id)
        .map(|_| StatusCode::NO_CONTENT)
        .ok_or(ApiError::NotFound)
}
