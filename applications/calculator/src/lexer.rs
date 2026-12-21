//! Turns text into tokens. Each token remembers its byte offset for error messages.

use crate::CalcError;

/// Token kinds.
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// A number literal.
    Num(f64),
    /// An identifier (variable or function name).
    Ident(String),
    /// One of `+ - * / % ^ ( ) =`.
    Op(char),
}

/// A token with its position.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// The kind.
    pub tok: Tok,
    /// Byte offset in the input.
    pub pos: usize,
}

/// Splits `input` into tokens.
///
/// # Errors
/// [`CalcError::UnexpectedChar`] or [`CalcError::InvalidNumber`].
pub fn tokenize(input: &str) -> Result<Vec<Token>, CalcError> {
    let mut out = Vec::new();
    let mut chars = input.char_indices().peekable();
    while let Some(&(pos, ch)) = chars.peek() {
        match ch {
            c if c.is_whitespace() => {
                chars.next();
            }
            '0'..='9' | '.' => {
                let mut end = pos;
                while let Some(&(i, c)) = chars.peek() {
                    if c.is_ascii_digit() || c == '.' || c == '_' {
                        end = i + c.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                let text = &input[pos..end];
                let value: f64 =
                    text.replace('_', "")
                        .parse()
                        .map_err(|_| CalcError::InvalidNumber {
                            text: text.to_owned(),
                            pos,
                        })?;
                out.push(Token {
                    tok: Tok::Num(value),
                    pos,
                });
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut end = pos;
                while let Some(&(i, c)) = chars.peek() {
                    if c.is_alphanumeric() || c == '_' {
                        end = i + c.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                out.push(Token {
                    tok: Tok::Ident(input[pos..end].to_owned()),
                    pos,
                });
            }
            '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')' | '=' => {
                chars.next();
                out.push(Token {
                    tok: Tok::Op(ch),
                    pos,
                });
            }
            _ => return Err(CalcError::UnexpectedChar { ch, pos }),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_with_positions() {
        let t = tokenize("x = 1_000.5*(y)").unwrap();
        let kinds: Vec<_> = t.iter().map(|t| t.tok.clone()).collect();
        assert_eq!(
            kinds,
            [
                Tok::Ident("x".into()),
                Tok::Op('='),
                Tok::Num(1000.5),
                Tok::Op('*'),
                Tok::Op('('),
                Tok::Ident("y".into()),
                Tok::Op(')')
            ]
        );
        assert_eq!(t[2].pos, 4);
    }

    #[test]
    fn reports_bad_input() {
        assert_eq!(
            tokenize("1 $ 2"),
            Err(CalcError::UnexpectedChar { ch: '$', pos: 2 })
        );
        assert!(matches!(
            tokenize("1.2.3"),
            Err(CalcError::InvalidNumber { pos: 0, .. })
        ));
    }
}
