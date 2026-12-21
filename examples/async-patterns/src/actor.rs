//! The actor pattern: one task owns the state; others send it messages.

use std::collections::HashMap;
use tokio::sync::{mpsc, oneshot};

// ANCHOR: actor
enum Command {
    Set {
        key: String,
        value: String,
    },
    Get {
        key: String,
        reply: oneshot::Sender<Option<String>>,
    },
}

/// Cloneable handle to a key-value actor. The map is owned by a single
/// task, so no lock exists anywhere. Requests are processed one at a time,
/// in arrival order.
#[derive(Clone, Debug)]
pub struct KvHandle {
    tx: mpsc::Sender<Command>,
}

/// The actor stopped (all handles dropped or the task ended).
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("actor is not running")]
pub struct ActorGone;

impl KvHandle {
    /// Spawns the actor with a bounded mailbox of `capacity` messages.
    /// The actor exits when the last handle is dropped.
    #[must_use]
    pub fn spawn(capacity: usize) -> Self {
        let (tx, mut rx) = mpsc::channel(capacity.max(1));
        tokio::spawn(async move {
            let mut map: HashMap<String, String> = HashMap::new();
            while let Some(cmd) = rx.recv().await {
                match cmd {
                    Command::Set { key, value } => {
                        map.insert(key, value);
                    }
                    Command::Get { key, reply } => {
                        // The requester may have given up (timeout); that's fine.
                        let _ = reply.send(map.get(&key).cloned());
                    }
                }
            }
        });
        Self { tx }
    }

    /// Stores a value. Waits if the mailbox is full (backpressure).
    ///
    /// # Errors
    /// [`ActorGone`] if the actor stopped.
    pub async fn set(
        &self,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), ActorGone> {
        let cmd = Command::Set {
            key: key.into(),
            value: value.into(),
        };
        self.tx.send(cmd).await.map_err(|_| ActorGone)
    }

    /// Reads a value (request/response through a oneshot channel).
    ///
    /// # Errors
    /// [`ActorGone`] if the actor stopped before replying.
    pub async fn get(&self, key: impl Into<String>) -> Result<Option<String>, ActorGone> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Get {
                key: key.into(),
                reply,
            })
            .await
            .map_err(|_| ActorGone)?;
        rx.await.map_err(|_| ActorGone)
    }
}
// ANCHOR_END: actor

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn set_then_get_from_many_tasks() {
        let kv = KvHandle::spawn(8);
        let mut tasks = tokio::task::JoinSet::new();
        for i in 0..50 {
            let kv = kv.clone();
            tasks.spawn(async move { kv.set(format!("k{i}"), i.to_string()).await });
        }
        while let Some(r) = tasks.join_next().await {
            r.unwrap().unwrap();
        }
        assert_eq!(kv.get("k42").await, Ok(Some("42".into())));
        assert_eq!(kv.get("missing").await, Ok(None));
    }

    #[tokio::test]
    async fn per_handle_order_is_preserved() {
        let kv = KvHandle::spawn(1);
        kv.set("x", "1").await.unwrap();
        kv.set("x", "2").await.unwrap();
        assert_eq!(kv.get("x").await.unwrap().as_deref(), Some("2"));
    }
}
