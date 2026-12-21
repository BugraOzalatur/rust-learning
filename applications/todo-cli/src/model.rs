//! Pure domain logic: no I/O.

use crate::TodoError;
use serde::{Deserialize, Serialize};

/// Maximum title length in characters, to bound file growth from bad input.
pub const MAX_TITLE_CHARS: usize = 200;

/// One task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// Stable id; never reused, even after removal.
    pub id: u32,
    /// Title (trimmed, non-empty).
    pub title: String,
    /// Completion flag.
    pub done: bool,
}

/// The persisted document. `next_id` makes ids monotonic across removals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoList {
    next_id: u32,
    tasks: Vec<Task>,
}

impl TodoList {
    /// Adds a task and returns its id.
    ///
    /// # Errors
    /// [`TodoError::Invalid`] for empty or too long titles, or when ids are exhausted.
    pub fn add(&mut self, title: &str) -> Result<u32, TodoError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(TodoError::Invalid("title must not be empty"));
        }
        if title.chars().count() > MAX_TITLE_CHARS {
            return Err(TodoError::Invalid("title longer than 200 characters"));
        }
        let id = self
            .next_id
            .checked_add(1)
            .ok_or(TodoError::Invalid("id space exhausted"))?;
        self.next_id = id;
        self.tasks.push(Task {
            id,
            title: title.to_owned(),
            done: false,
        });
        Ok(id)
    }

    /// Marks a task as done. Idempotent: completing a completed task is not an error.
    ///
    /// # Errors
    /// [`TodoError::NotFound`].
    pub fn complete(&mut self, id: u32) -> Result<&Task, TodoError> {
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(TodoError::NotFound(id))?;
        task.done = true;
        Ok(task)
    }

    /// Removes a task and returns it.
    ///
    /// # Errors
    /// [`TodoError::NotFound`].
    pub fn remove(&mut self, id: u32) -> Result<Task, TodoError> {
        let idx = self
            .tasks
            .iter()
            .position(|t| t.id == id)
            .ok_or(TodoError::NotFound(id))?;
        Ok(self.tasks.remove(idx)) // O(n) but keeps insertion order, which users expect
    }

    /// Removes all completed tasks; returns how many were removed.
    pub fn clear_done(&mut self) -> usize {
        let before = self.tasks.len();
        self.tasks.retain(|t| !t.done);
        before - self.tasks.len()
    }

    /// Tasks in insertion order, optionally only pending ones.
    pub fn iter(&self, pending_only: bool) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(move |t| !pending_only || !t.done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_monotonic_across_removals() {
        let mut l = TodoList::default();
        assert_eq!(l.add("a").unwrap(), 1);
        assert_eq!(l.add("b").unwrap(), 2);
        l.remove(2).unwrap();
        assert_eq!(l.add("c").unwrap(), 3, "id 2 is never reused");
    }

    #[test]
    fn validation() {
        let mut l = TodoList::default();
        assert!(matches!(l.add("   "), Err(TodoError::Invalid(_))));
        assert!(matches!(
            l.add(&"x".repeat(201)),
            Err(TodoError::Invalid(_))
        ));
        assert!(
            l.add(&"é".repeat(200)).is_ok(),
            "limit counts chars, not bytes"
        );
        assert_eq!(l.iter(false).next().unwrap().title.chars().count(), 200);
    }

    #[test]
    fn complete_is_idempotent_and_clear_done() {
        let mut l = TodoList::default();
        let a = l.add("a").unwrap();
        l.add("b").unwrap();
        l.complete(a).unwrap();
        l.complete(a).unwrap();
        assert_eq!(l.iter(true).count(), 1);
        assert_eq!(l.clear_done(), 1);
        assert_eq!(l.iter(false).count(), 1);
        assert!(matches!(l.complete(99), Err(TodoError::NotFound(99))));
    }

    #[test]
    fn id_exhaustion_is_an_error_not_a_wrap() {
        let mut l = TodoList {
            next_id: u32::MAX,
            tasks: vec![],
        };
        assert!(matches!(
            l.add("x"),
            Err(TodoError::Invalid("id space exhausted"))
        ));
    }
}
