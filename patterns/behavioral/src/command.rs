//! # Command (with undo/redo)
//!
//! **Problem.** Represent operations as values: queue them, log them, replay
//! them, or undo them.
//!
//! **Rust idiom.** An `enum` of commands, plus `apply` and an `inverse`
//! computed at apply time (the inverse may need data that only exists then,
//! such as the old text). Serializable, inspectable and testable, unlike
//! `Box<dyn Fn>` closures.

/// Text editing commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Insert `text` at byte offset `at`.
    Insert {
        /// Byte offset (must be a char boundary).
        at: usize,
        /// Text to insert.
        text: String,
    },
    /// Delete `len` bytes starting at `at`.
    Delete {
        /// Byte offset.
        at: usize,
        /// Length in bytes.
        len: usize,
    },
}

/// A command that doesn't fit the current document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidEdit(pub Edit);

/// A document with undo/redo history.
#[derive(Debug, Default)]
pub struct Editor {
    text: String,
    undo: Vec<Edit>, // inverses of applied commands
    redo: Vec<Edit>,
}

impl Editor {
    /// Current text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Applies `e`, returning its inverse. Validates first, so a bad command changes nothing.
    fn apply_raw(&mut self, e: &Edit) -> Result<Edit, InvalidEdit> {
        match e {
            Edit::Insert { at, text } if self.text.is_char_boundary(*at) => {
                self.text.insert_str(*at, text);
                Ok(Edit::Delete {
                    at: *at,
                    len: text.len(),
                })
            }
            Edit::Delete { at, len }
                if at
                    .checked_add(*len)
                    .is_some_and(|end| end <= self.text.len())
                    && self.text.is_char_boundary(*at)
                    && self.text.is_char_boundary(at + len) =>
            {
                let removed: String = self.text.drain(*at..at + len).collect();
                Ok(Edit::Insert {
                    at: *at,
                    text: removed,
                })
            }
            _ => Err(InvalidEdit(e.clone())),
        }
    }

    /// Executes a new command (clears the redo stack).
    ///
    /// # Errors
    /// [`InvalidEdit`] if offsets are out of range or not on char boundaries.
    pub fn execute(&mut self, e: &Edit) -> Result<(), InvalidEdit> {
        let inverse = self.apply_raw(e)?;
        self.undo.push(inverse);
        self.redo.clear();
        Ok(())
    }

    /// Undoes the last command; `false` if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(inv) = self.undo.pop() else {
            return false;
        };
        let redo = self
            .apply_raw(&inv)
            .expect("inverse of an applied edit is always valid");
        self.redo.push(redo);
        true
    }

    /// Redoes the last undone command; `false` if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(cmd) = self.redo.pop() else {
            return false;
        };
        let inv = self
            .apply_raw(&cmd)
            .expect("redo of an undone edit is always valid");
        self.undo.push(inv);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_round_trip() {
        let mut ed = Editor::default();
        ed.execute(&Edit::Insert {
            at: 0,
            text: "hello".into(),
        })
        .expect("valid");
        ed.execute(&Edit::Insert {
            at: 5,
            text: " world".into(),
        })
        .expect("valid");
        ed.execute(&Edit::Delete { at: 0, len: 6 }).expect("valid");
        assert_eq!(ed.text(), "world");
        assert!(ed.undo());
        assert_eq!(ed.text(), "hello world");
        assert!(ed.undo() && ed.undo());
        assert_eq!(ed.text(), "");
        assert!(!ed.undo());
        assert!(ed.redo() && ed.redo());
        assert_eq!(ed.text(), "hello world");
        ed.execute(&Edit::Insert {
            at: 0,
            text: ">".into(),
        })
        .expect("valid");
        assert!(!ed.redo(), "a new command clears redo");
    }

    #[test]
    fn invalid_commands_change_nothing() {
        let mut ed = Editor::default();
        ed.execute(&Edit::Insert {
            at: 0,
            text: "ünï".into(),
        })
        .expect("valid");
        assert!(ed.execute(&Edit::Delete { at: 1, len: 1 }).is_err()); // inside 'ü'
        assert!(ed.execute(&Edit::Delete { at: 0, len: 99 }).is_err());
        assert!(
            ed.execute(&Edit::Delete {
                at: usize::MAX,
                len: 2
            })
            .is_err()
        ); // overflow-safe
        assert!(
            ed.execute(&Edit::Insert {
                at: 100,
                text: "x".into()
            })
            .is_err()
        );
        assert_eq!(ed.text(), "ünï");
    }
}
