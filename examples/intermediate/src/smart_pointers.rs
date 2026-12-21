//! `Box`, `Rc`/`Weak`, `RefCell`, `Arc`/`Mutex` and `Cow`: one realistic use each.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::thread;

// ANCHOR: box_recursive
/// `Box<T>` gives single ownership of a heap value. It is needed here because
/// a recursive type would otherwise have infinite size.
#[derive(Debug)]
pub enum Expr {
    /// A literal.
    Num(i64),
    /// Sum of two sub-expressions.
    Add(Box<Expr>, Box<Expr>),
    /// Product of two sub-expressions.
    Mul(Box<Expr>, Box<Expr>),
}

impl Expr {
    /// Evaluates with checked arithmetic.
    #[must_use]
    pub fn eval(&self) -> Option<i64> {
        match self {
            Expr::Num(n) => Some(*n),
            Expr::Add(a, b) => a.eval()?.checked_add(b.eval()?),
            Expr::Mul(a, b) => a.eval()?.checked_mul(b.eval()?),
        }
    }
}
// ANCHOR_END: box_recursive

// ANCHOR: rc_weak_tree
/// A tree whose children are owned by their parent (`Rc`) and whose parent
/// link is non-owning (`Weak`), so there is no reference cycle and no leak.
#[derive(Debug)]
pub struct Node {
    /// Node label.
    pub name: String,
    parent: RefCell<Weak<Node>>,
    children: RefCell<Vec<Rc<Node>>>,
}

impl Node {
    /// Creates a detached node.
    #[must_use]
    pub fn new(name: &str) -> Rc<Self> {
        Rc::new(Self {
            name: name.to_owned(),
            parent: RefCell::new(Weak::new()),
            children: RefCell::new(Vec::new()),
        })
    }

    /// Attaches `child` under `parent`.
    pub fn add_child(parent: &Rc<Self>, child: Rc<Self>) {
        *child.parent.borrow_mut() = Rc::downgrade(parent);
        parent.children.borrow_mut().push(child);
    }

    /// Path from the root, following `Weak` parent links.
    #[must_use]
    pub fn path(&self) -> String {
        match self.parent.borrow().upgrade() {
            Some(p) => format!("{}/{}", p.path(), self.name),
            None => self.name.clone(),
        }
    }
}
// ANCHOR_END: rc_weak_tree

// ANCHOR: arc_mutex
/// `Arc<Mutex<T>>` shares mutable state across threads. Scoped threads would
/// avoid the `Arc` (see `docs/08-concurrency`). It is used here to show the
/// pattern needed for `'static` threads.
#[must_use]
pub fn parallel_count(workers: usize, increments: usize) -> usize {
    let counter = Arc::new(Mutex::new(0usize));
    let handles: Vec<_> = (0..workers)
        .map(|_| {
            let counter = Arc::clone(&counter); // cheap: bumps an atomic refcount
            thread::spawn(move || {
                for _ in 0..increments {
                    // A poisoned lock means another thread panicked mid-update.
                    // This counter has no invariant to break, so the value is recovered.
                    *counter
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("worker panicked");
    }
    // Edition 2024 drops tail-expression temporaries (the guard) before locals
    // (`counter`), so no `let` is needed (edition guide: "tail-expr-temporary-scope").
    *counter
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
// ANCHOR_END: arc_mutex

// ANCHOR: cow
/// `Cow` borrows when no change is needed and allocates only when it must.
#[must_use]
pub fn escape_html(input: &str) -> Cow<'_, str> {
    if !input.contains(['<', '>', '&', '"', '\'']) {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len() + 16);
    for c in input.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    Cow::Owned(out)
}
// ANCHOR_END: cow

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expression_tree() {
        use Expr::{Add, Mul, Num};
        let e = Add(
            Box::new(Num(2)),
            Box::new(Mul(Box::new(Num(3)), Box::new(Num(4)))),
        );
        assert_eq!(e.eval(), Some(14));
        let overflow = Mul(Box::new(Num(i64::MAX)), Box::new(Num(2)));
        assert_eq!(overflow.eval(), None);
    }

    #[test]
    fn weak_parent_links_do_not_leak() {
        let root = Node::new("root");
        let child = Node::new("etc");
        Node::add_child(&root, Rc::clone(&child));
        assert_eq!(child.path(), "root/etc");
        assert_eq!(
            Rc::strong_count(&root),
            1,
            "child holds only a Weak to root"
        );
        assert_eq!(
            Rc::strong_count(&child),
            2,
            "owned by `child` and by root.children"
        );
        drop(root);
        assert_eq!(child.path(), "etc", "parent is gone; Weak upgrade fails");
    }

    #[test]
    fn mutex_counter_is_exact() {
        assert_eq!(parallel_count(4, 1000), 4000);
    }

    #[test]
    fn cow_borrows_when_possible() {
        assert!(matches!(escape_html("plain"), Cow::Borrowed("plain")));
        assert_eq!(escape_html("<a href='x'>"), "&lt;a href=&#39;x&#39;&gt;");
    }
}
