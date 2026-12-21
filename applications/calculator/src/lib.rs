//! Arithmetic expression calculator.
//!
//! Pipeline: `&str` → [`lexer::tokenize`] → tokens → [`parser::parse`] → [`Expr`] tree →
//! [`Expr::eval`] with an [`Env`] of variables.
//!
//! Grammar (lowest to highest precedence):
//! ```text
//! statement := IDENT '=' expr | expr
//! expr      := term (('+' | '-') term)*
//! term      := unary (('*' | '/' | '%') unary)*
//! unary     := '-' unary | power
//! power     := atom ('^' unary)?          // right-associative: 2^3^2 = 2^9
//! atom      := NUMBER | IDENT | IDENT '(' expr ')' | '(' expr ')'
//! ```

pub mod lexer;
pub mod parser;

use std::collections::HashMap;
use thiserror::Error;

pub use parser::{Expr, Statement};

/// Any error, with the byte offset in the input where it was detected.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum CalcError {
    /// A character that can't start a token.
    #[error("unexpected character {ch:?} at {pos}")]
    UnexpectedChar {
        /// The character.
        ch: char,
        /// Byte offset.
        pos: usize,
    },
    /// A malformed number such as `1.2.3`.
    #[error("invalid number {text:?} at {pos}")]
    InvalidNumber {
        /// The text.
        text: String,
        /// Byte offset.
        pos: usize,
    },
    /// The parser expected something else.
    #[error("expected {expected} at {pos}")]
    Syntax {
        /// What was expected.
        expected: &'static str,
        /// Byte offset.
        pos: usize,
    },
    /// Variable not defined.
    #[error("unknown variable {0:?}")]
    UnknownVariable(String),
    /// Function not defined.
    #[error("unknown function {0:?}")]
    UnknownFunction(String),
    /// Division or remainder by zero.
    #[error("division by zero")]
    DivisionByZero,
    /// Result is NaN or infinite (e.g. `sqrt(-1)`, overflow).
    #[error("result is not a finite number")]
    NotFinite,
    /// Expression nesting deeper than [`parser::MAX_DEPTH`] (protects the stack).
    #[error("expression nested too deeply")]
    TooDeep,
}

/// Variables, with `pi`, `e` and `ans` (the last result) predefined.
#[derive(Debug, Clone)]
pub struct Env {
    vars: HashMap<String, f64>,
}

impl Default for Env {
    fn default() -> Self {
        let vars = HashMap::from([
            ("pi".to_owned(), std::f64::consts::PI),
            ("e".to_owned(), std::f64::consts::E),
            ("ans".to_owned(), 0.0),
        ]);
        Self { vars }
    }
}

impl Env {
    /// Looks up a variable.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<f64> {
        self.vars.get(name).copied()
    }

    /// Parses and evaluates one line, updating `ans` and assignments.
    ///
    /// # Errors
    /// Any [`CalcError`]; the environment is unchanged on error.
    pub fn eval_line(&mut self, input: &str) -> Result<f64, CalcError> {
        let tokens = lexer::tokenize(input)?;
        let value = match parser::parse(&tokens)? {
            Statement::Assign(name, expr) => {
                let v = expr.eval(self)?;
                self.vars.insert(name, v);
                v
            }
            Statement::Expr(expr) => expr.eval(self)?,
        };
        self.vars.insert("ans".to_owned(), value);
        Ok(value)
    }
}

/// Evaluates a standalone expression with the default environment.
///
/// ```
/// assert_eq!(calculator::eval("2 + 3 * 4"), Ok(14.0));
/// assert_eq!(calculator::eval("-2^2"), Ok(-4.0));
/// assert!(calculator::eval("1 / 0").is_err());
/// ```
///
/// # Errors
/// Any [`CalcError`].
pub fn eval(input: &str) -> Result<f64, CalcError> {
    Env::default().eval_line(input)
}
