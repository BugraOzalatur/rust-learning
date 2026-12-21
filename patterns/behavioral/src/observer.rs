//! # Observer
//!
//! **Problem.** Notify interested parties when something happens, without the
//! source knowing who they are.
//!
//! **Rust idioms:**
//! 1. **Callbacks** (`Box<dyn FnMut(&Event)>`) with an explicit
//!    subscription id for unsubscribing. Synchronous, single-threaded, simple.
//! 2. **Channels**: each observer holds a `Receiver`. Decoupled in time and
//!    across threads; disconnected receivers are pruned automatically.
//!    (For async code: `tokio::sync::broadcast` or `watch`.)
//!
//! **Avoid** observers holding `Rc<RefCell<Subject>>` back-references; that
//! produces reference cycles (memory leaks) and re-entrancy panics.

use std::collections::BTreeMap;
use std::sync::mpsc;

/// What happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A price changed.
    PriceChanged {
        /// Item.
        sku: String,
        /// New price in cents.
        cents: u64,
    },
}

/// Opaque subscription handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SubscriptionId(u64);

type Callback = Box<dyn FnMut(&Event)>;

/// Callback-based subject.
#[derive(Default)]
pub struct EventBus {
    next_id: u64,
    // BTreeMap: notification order = subscription order, deterministically.
    subscribers: BTreeMap<SubscriptionId, Callback>,
}

impl std::fmt::Debug for EventBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventBus")
            .field("subscribers", &self.subscribers.len())
            .finish()
    }
}

impl EventBus {
    /// Registers a callback.
    pub fn subscribe(&mut self, f: impl FnMut(&Event) + 'static) -> SubscriptionId {
        let id = SubscriptionId(self.next_id);
        self.next_id += 1;
        self.subscribers.insert(id, Box::new(f));
        id
    }

    /// Removes a callback; returns whether it existed.
    pub fn unsubscribe(&mut self, id: SubscriptionId) -> bool {
        self.subscribers.remove(&id).is_some()
    }

    /// Calls every subscriber.
    pub fn publish(&mut self, e: &Event) {
        for f in self.subscribers.values_mut() {
            f(e);
        }
    }
}

/// Channel-based subject: observers can live on other threads.
#[derive(Debug, Default)]
pub struct ChannelBus {
    senders: Vec<mpsc::Sender<Event>>,
}

impl ChannelBus {
    /// Returns a receiver that gets every future event.
    pub fn subscribe(&mut self) -> mpsc::Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        self.senders.push(tx);
        rx
    }

    /// Sends to all live receivers and drops the ones that hung up.
    /// (Unbounded per subscriber for brevity. In production use a bounded channel and
    /// decide what to do with slow consumers: block, drop or disconnect them.)
    pub fn publish(&mut self, e: &Event) {
        self.senders.retain(|tx| tx.send(e.clone()).is_ok());
    }

    /// Live subscriber count.
    #[must_use]
    pub fn subscribers(&self) -> usize {
        self.senders.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn ev(cents: u64) -> Event {
        Event::PriceChanged {
            sku: "x".into(),
            cents,
        }
    }

    #[test]
    fn callbacks_subscribe_and_unsubscribe() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let mut bus = EventBus::default();
        let s1 = Rc::clone(&seen);
        let id = bus.subscribe(move |e| s1.borrow_mut().push(format!("a:{e:?}")));
        let s2 = Rc::clone(&seen);
        bus.subscribe(move |_| s2.borrow_mut().push("b".into()));
        bus.publish(&ev(1));
        assert!(bus.unsubscribe(id));
        assert!(!bus.unsubscribe(id));
        bus.publish(&ev(2));
        assert_eq!(seen.borrow().len(), 3); // a, b, then b only
        assert_eq!(seen.borrow()[2], "b");
    }

    #[test]
    fn channels_prune_disconnected_observers_and_cross_threads() {
        let mut bus = ChannelBus::default();
        let rx1 = bus.subscribe();
        let rx2 = bus.subscribe();
        drop(rx2);
        let t = std::thread::spawn(move || rx1.recv().expect("event"));
        bus.publish(&ev(7));
        assert_eq!(t.join().expect("thread"), ev(7));
        assert_eq!(bus.subscribers(), 1); // rx2 pruned on publish
        bus.publish(&ev(8)); // rx1 is gone now (thread ended)
        assert_eq!(bus.subscribers(), 0);
    }
}
