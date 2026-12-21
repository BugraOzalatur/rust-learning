//! # Composite
//!
//! **Problem.** Treat individual objects and groups of objects uniformly
//! (file systems, UI trees, expression trees, organization charts).
//!
//! **Rust idiom.** A recursive `enum`. Leaves and groups are variants;
//! recursion goes through `Vec` or `Box`. Operations are functions that
//! `match`, so adding an operation is easy. (Adding a node kind means
//! touching every match; the compiler lists them all.)
//!
//! **Watch out:** deep recursion can overflow the stack on untrusted, deeply
//! nested input. Use an explicit stack (as `total_size_iterative` does) or a depth limit.

/// A file-system-like tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// A file with a size in bytes.
    File {
        /// Name.
        name: String,
        /// Size in bytes.
        size: u64,
    },
    /// A directory containing more nodes.
    Dir {
        /// Name.
        name: String,
        /// Children.
        children: Vec<Node>,
    },
}

impl Node {
    /// Convenience constructor for a file.
    #[must_use]
    pub fn file(name: &str, size: u64) -> Self {
        Self::File {
            name: name.to_owned(),
            size,
        }
    }

    /// Convenience constructor for a directory.
    #[must_use]
    pub fn dir(name: &str, children: Vec<Self>) -> Self {
        Self::Dir {
            name: name.to_owned(),
            children,
        }
    }

    /// Total size: the same call works on a file or a whole tree.
    #[must_use]
    pub fn total_size(&self) -> u64 {
        match self {
            Self::File { size, .. } => *size,
            Self::Dir { children, .. } => children.iter().map(Self::total_size).sum(),
        }
    }

    /// The same computation without recursion: safe for arbitrarily deep trees.
    #[must_use]
    pub fn total_size_iterative(&self) -> u64 {
        let mut stack = vec![self];
        let mut total = 0;
        while let Some(n) = stack.pop() {
            match n {
                Self::File { size, .. } => total += size,
                Self::Dir { children, .. } => stack.extend(children),
            }
        }
        total
    }

    /// Paths of all files, depth-first.
    #[must_use]
    pub fn file_paths(&self) -> Vec<String> {
        fn walk(n: &Node, prefix: &str, out: &mut Vec<String>) {
            match n {
                Node::File { name, .. } => out.push(format!("{prefix}{name}")),
                Node::Dir { name, children } => {
                    let p = format!("{prefix}{name}/");
                    for c in children {
                        walk(c, &p, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(self, "", &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_operations_on_leaves_and_trees() {
        let tree = Node::dir(
            "root",
            vec![
                Node::file("a.txt", 10),
                Node::dir(
                    "src",
                    vec![Node::file("main.rs", 30), Node::dir("empty", vec![])],
                ),
            ],
        );
        assert_eq!(tree.total_size(), 40);
        assert_eq!(tree.total_size_iterative(), 40);
        assert_eq!(Node::file("x", 5).total_size(), 5);
        assert_eq!(tree.file_paths(), ["root/a.txt", "root/src/main.rs"]);
    }

    #[test]
    fn iterative_version_handles_very_deep_trees() {
        let mut n = Node::file("leaf", 1);
        for i in 0..100_000 {
            n = Node::dir(&i.to_string(), vec![n]);
        }
        assert_eq!(n.total_size_iterative(), 1);
        // Dropping a 100k-deep tree recursively would overflow the stack in the default
        // drop glue, so dismantle it iteratively.
        let mut stack = vec![n];
        while let Some(node) = stack.pop() {
            if let Node::Dir { children, .. } = node {
                stack.extend(children);
            }
        }
    }
}
