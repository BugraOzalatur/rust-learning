//! Application state and operations: plain Rust, no GUI types, fully unit-tested.
//! The UI layer only reads this state and calls these methods.

/// One task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Stable id (survives deletions of other tasks).
    pub id: u64,
    /// Text, trimmed, 1–200 characters.
    pub text: String,
    /// Completed?
    pub done: bool,
}

/// Which tasks to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// Everything.
    #[default]
    All,
    /// Not done.
    Active,
    /// Done.
    Completed,
}

/// The whole application state.
#[derive(Debug, Default)]
pub struct State {
    tasks: Vec<Task>,
    next_id: u64,
    /// Text currently in the input box (owned by the UI, validated on submit).
    pub draft: String,
    /// Current filter.
    pub filter: Filter,
    /// Last validation message, shown under the input.
    pub error: Option<&'static str>,
}

impl State {
    /// Validates and adds `draft` as a new task; clears the draft on success.
    pub fn submit(&mut self) {
        let text = self.draft.trim();
        let len = text.chars().count();
        if len == 0 {
            self.error = Some("Enter some text first");
            return;
        }
        if len > 200 {
            self.error = Some("Tasks are limited to 200 characters");
            return;
        }
        self.next_id += 1;
        self.tasks.push(Task {
            id: self.next_id,
            text: text.to_owned(),
            done: false,
        });
        self.draft.clear();
        self.error = None;
    }

    /// Flips completion of task `id` (no-op if it doesn't exist).
    pub fn toggle(&mut self, id: u64) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.done = !t.done;
        }
    }

    /// Removes task `id`.
    pub fn remove(&mut self, id: u64) {
        self.tasks.retain(|t| t.id != id);
    }

    /// Removes all completed tasks; returns how many were removed.
    pub fn clear_completed(&mut self) -> usize {
        let before = self.tasks.len();
        self.tasks.retain(|t| !t.done);
        before - self.tasks.len()
    }

    /// Tasks matching the current filter.
    pub fn visible(&self) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(move |t| match self.filter {
            Filter::All => true,
            Filter::Active => !t.done,
            Filter::Completed => t.done,
        })
    }

    /// Number of tasks not yet done.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.tasks.iter().filter(|t| !t.done).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(texts: &[&str]) -> State {
        let mut s = State::default();
        for t in texts {
            s.draft = (*t).to_owned();
            s.submit();
        }
        s
    }

    #[test]
    fn submit_validates_and_clears_draft() {
        let mut s = State {
            draft: "   ".into(),
            ..State::default()
        };
        s.submit();
        assert_eq!(s.error, Some("Enter some text first"));
        s.draft = "  buy milk ".into();
        s.submit();
        assert_eq!((s.error, s.draft.as_str()), (None, ""));
        assert_eq!(
            s.visible().next().map(|t| t.text.as_str()),
            Some("buy milk")
        );
        s.draft = "x".repeat(201);
        s.submit();
        assert!(s.error.is_some());
    }

    #[test]
    fn toggle_filter_and_clear() {
        let mut s = with(&["a", "b", "c"]);
        s.toggle(2);
        assert_eq!(s.remaining(), 2);
        s.filter = Filter::Completed;
        assert_eq!(s.visible().map(|t| t.id).collect::<Vec<_>>(), [2]);
        s.filter = Filter::Active;
        assert_eq!(s.visible().count(), 2);
        assert_eq!(s.clear_completed(), 1);
        s.remove(1);
        s.filter = Filter::All;
        assert_eq!(
            s.visible().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["c"]
        );
        s.toggle(99); // unknown id: no panic
    }

    #[test]
    fn ids_stay_stable_after_removal() {
        let mut s = with(&["a", "b"]);
        s.remove(1);
        s.draft = "c".into();
        s.submit();
        assert_eq!(s.visible().map(|t| t.id).collect::<Vec<_>>(), [2, 3]);
    }
}
