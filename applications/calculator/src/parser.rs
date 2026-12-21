//! Recursive-descent parser producing an [`Expr`] tree, and its evaluator.

use crate::lexer::{Tok, Token};
use crate::{CalcError, Env};

/// Maximum nesting depth. Recursive descent uses the call stack, so untrusted input like
/// `((((...` must be bounded to avoid a stack overflow.
pub const MAX_DEPTH: usize = 256;

/// Expression tree. `Box` gives the recursive enum a known size.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Literal.
    Num(f64),
    /// Variable reference.
    Var(String),
    /// Negation.
    Neg(Box<Expr>),
    /// Binary operation.
    Bin(Box<Expr>, char, Box<Expr>),
    /// Function call with one argument.
    Call(String, Box<Expr>),
}

/// A parsed line.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// `name = expr`.
    Assign(String, Expr),
    /// A bare expression.
    Expr(Expr),
}

struct Parser<'t> {
    tokens: &'t [Token],
    i: usize,
    depth: usize,
    end: usize,
}

/// Parses a token stream into a [`Statement`].
///
/// # Errors
/// [`CalcError::Syntax`] (with position) or [`CalcError::TooDeep`].
pub fn parse(tokens: &[Token]) -> Result<Statement, CalcError> {
    let end = tokens.last().map_or(0, |t| t.pos + 1);
    let mut p = Parser {
        tokens,
        i: 0,
        depth: 0,
        end,
    };
    let stmt = match (tokens.first(), tokens.get(1)) {
        (
            Some(Token {
                tok: Tok::Ident(name),
                ..
            }),
            Some(Token {
                tok: Tok::Op('='), ..
            }),
        ) => {
            p.i = 2;
            Statement::Assign(name.clone(), p.expr()?)
        }
        _ => Statement::Expr(p.expr()?),
    };
    if p.i < tokens.len() {
        return Err(CalcError::Syntax {
            expected: "operator or end of input",
            pos: p.pos(),
        });
    }
    Ok(stmt)
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.i).map(|t| &t.tok)
    }
    fn pos(&self) -> usize {
        self.tokens.get(self.i).map_or(self.end, |t| t.pos)
    }
    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Tok::Op(op)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn enter(&mut self) -> Result<(), CalcError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            Err(CalcError::TooDeep)
        } else {
            Ok(())
        }
    }

    fn expr(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.term()?;
        while let Some(&Tok::Op(op @ ('+' | '-'))) = self.peek() {
            self.i += 1;
            lhs = Expr::Bin(Box::new(lhs), op, Box::new(self.term()?));
        }
        Ok(lhs)
    }

    fn term(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.unary()?;
        while let Some(&Tok::Op(op @ ('*' | '/' | '%'))) = self.peek() {
            self.i += 1;
            lhs = Expr::Bin(Box::new(lhs), op, Box::new(self.unary()?));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr, CalcError> {
        self.enter()?;
        let e = if self.eat('-') {
            Expr::Neg(Box::new(self.unary()?))
        } else {
            self.power()?
        };
        self.depth -= 1;
        Ok(e)
    }

    fn power(&mut self) -> Result<Expr, CalcError> {
        let base = self.atom()?;
        if self.eat('^') {
            // Exponent parsed with `unary`, so `2^-1` works and `^` is right-associative.
            return Ok(Expr::Bin(Box::new(base), '^', Box::new(self.unary()?)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Expr, CalcError> {
        let pos = self.pos();
        match self.tokens.get(self.i).map(|t| &t.tok) {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(Expr::Num(*n))
            }
            Some(Tok::Ident(name)) => {
                self.i += 1;
                if self.eat('(') {
                    let arg = self.expr()?;
                    self.close()?;
                    Ok(Expr::Call(name.clone(), Box::new(arg)))
                } else {
                    Ok(Expr::Var(name.clone()))
                }
            }
            Some(Tok::Op('(')) => {
                self.i += 1;
                let e = self.expr()?;
                self.close()?;
                Ok(e)
            }
            _ => Err(CalcError::Syntax {
                expected: "number, name or '('",
                pos,
            }),
        }
    }

    fn close(&mut self) -> Result<(), CalcError> {
        if self.eat(')') {
            Ok(())
        } else {
            Err(CalcError::Syntax {
                expected: "')'",
                pos: self.pos(),
            })
        }
    }
}

impl Expr {
    /// Evaluates the tree. Every result is checked for NaN/infinity.
    ///
    /// # Errors
    /// Unknown names, division by zero, or a non-finite result.
    pub fn eval(&self, env: &Env) -> Result<f64, CalcError> {
        let v = match self {
            Self::Num(n) => *n,
            Self::Var(name) => env
                .get(name)
                .ok_or_else(|| CalcError::UnknownVariable(name.clone()))?,
            Self::Neg(e) => -e.eval(env)?,
            Self::Bin(l, op, r) => {
                let (a, b) = (l.eval(env)?, r.eval(env)?);
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' | '%' if b == 0.0 => return Err(CalcError::DivisionByZero),
                    '/' => a / b,
                    '%' => a % b,
                    '^' => a.powf(b),
                    _ => unreachable!("parser only produces + - * / % ^"),
                }
            }
            Self::Call(f, arg) => {
                let x = arg.eval(env)?;
                match f.as_str() {
                    "sqrt" => x.sqrt(),
                    "abs" => x.abs(),
                    "ln" => x.ln(),
                    "log10" => x.log10(),
                    "sin" => x.sin(),
                    "cos" => x.cos(),
                    "tan" => x.tan(),
                    "round" => x.round(),
                    "floor" => x.floor(),
                    "ceil" => x.ceil(),
                    _ => return Err(CalcError::UnknownFunction(f.clone())),
                }
            }
        };
        if v.is_finite() {
            Ok(v)
        } else {
            Err(CalcError::NotFinite)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{CalcError, Env, eval};

    #[test]
    fn precedence_and_associativity() {
        assert_eq!(eval("1 + 2 * 3"), Ok(7.0));
        assert_eq!(eval("(1 + 2) * 3"), Ok(9.0));
        assert_eq!(eval("10 - 4 - 3"), Ok(3.0), "left-associative");
        assert_eq!(eval("2 ^ 3 ^ 2"), Ok(512.0), "right-associative");
        assert_eq!(eval("-2 ^ 2"), Ok(-4.0), "^ binds tighter than unary minus");
        assert_eq!(eval("2 ^ -1"), Ok(0.5));
        assert_eq!(eval("7 % 3"), Ok(1.0));
        assert_eq!(eval("sqrt(16) + abs(-2)"), Ok(6.0));
    }

    #[test]
    fn errors_have_positions() {
        assert_eq!(
            eval("1 +"),
            Err(CalcError::Syntax {
                expected: "number, name or '('",
                pos: 3
            })
        );
        assert_eq!(
            eval("(1 + 2"),
            Err(CalcError::Syntax {
                expected: "')'",
                pos: 6
            })
        );
        assert_eq!(
            eval("1 2"),
            Err(CalcError::Syntax {
                expected: "operator or end of input",
                pos: 2
            })
        );
        assert_eq!(eval("1 % 0"), Err(CalcError::DivisionByZero));
        assert_eq!(eval("sqrt(-1)"), Err(CalcError::NotFinite));
        assert_eq!(eval("10 ^ 400"), Err(CalcError::NotFinite));
        assert_eq!(
            eval("foo(1)"),
            Err(CalcError::UnknownFunction("foo".into()))
        );
    }

    #[test]
    fn deep_nesting_is_rejected_not_a_stack_overflow() {
        let deep = format!("{}1{}", "(".repeat(10_000), ")".repeat(10_000));
        assert_eq!(eval(&deep), Err(CalcError::TooDeep));
        let minus = format!("{}1", "-".repeat(10_000));
        assert_eq!(eval(&minus), Err(CalcError::TooDeep));
    }

    #[test]
    fn variables_and_ans() {
        let mut env = Env::default();
        assert_eq!(env.eval_line("r = 2"), Ok(2.0));
        let area = env.eval_line("pi * r ^ 2").unwrap();
        assert!((area - 12.566_370_614).abs() < 1e-6);
        assert_eq!(env.eval_line("ans * 0"), Ok(0.0));
        assert_eq!(
            env.eval_line("nope + 1"),
            Err(CalcError::UnknownVariable("nope".into()))
        );
        assert_eq!(
            env.get("ans"),
            Some(0.0),
            "failed line leaves ans unchanged"
        );
    }
}
