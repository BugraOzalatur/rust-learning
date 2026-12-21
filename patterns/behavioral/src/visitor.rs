//! # Visitor
//!
//! **Problem.** Run many different operations over a fixed set of node types
//! (an AST, a document model) without putting every operation into the nodes.
//!
//! **Rust idiom.** With an `enum`, a visitor is usually just a function with
//! a `match`: double dispatch is unnecessary. A `Visitor` trait with default
//! "walk" methods pays off when many operations share the *traversal* and
//! each one only cares about a few node kinds. This is how `syn::visit` and
//! `serde`'s visitors work.

/// A tiny expression language.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Number literal.
    Num(f64),
    /// Variable reference.
    Var(String),
    /// Addition.
    Add(Box<Expr>, Box<Expr>),
    /// Multiplication.
    Mul(Box<Expr>, Box<Expr>),
}

/// Visitor with default traversal. Implementors override only what they need.
pub trait Visitor {
    /// Called for every node; the default walks into children.
    fn visit(&mut self, e: &Expr) {
        match e {
            Expr::Num(n) => self.visit_num(*n),
            Expr::Var(v) => self.visit_var(v),
            Expr::Add(a, b) | Expr::Mul(a, b) => {
                self.visit(a);
                self.visit(b);
            }
        }
    }
    /// A number literal.
    fn visit_num(&mut self, _n: f64) {}
    /// A variable.
    fn visit_var(&mut self, _name: &str) {}
}

/// Collects variable names: overrides one method and reuses the traversal.
#[derive(Debug, Default)]
pub struct FreeVars(pub Vec<String>);

impl Visitor for FreeVars {
    fn visit_var(&mut self, name: &str) {
        if !self.0.iter().any(|v| v == name) {
            self.0.push(name.to_owned());
        }
    }
}

/// An operation that needs every node kind is clearest as a plain `match`.
pub fn eval(e: &Expr, lookup: &dyn Fn(&str) -> Option<f64>) -> Option<f64> {
    Some(match e {
        Expr::Num(n) => *n,
        Expr::Var(v) => lookup(v)?,
        Expr::Add(a, b) => eval(a, lookup)? + eval(b, lookup)?,
        Expr::Mul(a, b) => eval(a, lookup)? * eval(b, lookup)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Expr {
        // (x + 2) * (x + y)
        let x = || Box::new(Expr::Var("x".into()));
        Expr::Mul(
            Box::new(Expr::Add(x(), Box::new(Expr::Num(2.0)))),
            Box::new(Expr::Add(x(), Box::new(Expr::Var("y".into())))),
        )
    }

    #[test]
    fn visitor_reuses_traversal() {
        let mut fv = FreeVars::default();
        fv.visit(&sample());
        assert_eq!(fv.0, ["x", "y"]);
    }

    #[test]
    fn match_based_operation() {
        let env = |v: &str| match v {
            "x" => Some(1.0),
            "y" => Some(3.0),
            _ => None,
        };
        assert_eq!(eval(&sample(), &env), Some(12.0));
        assert_eq!(eval(&Expr::Var("z".into()), &env), None);
    }
}
