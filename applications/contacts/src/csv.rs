//! Minimal RFC 4180 CSV: quoted fields, `""` escapes, commas and newlines inside quotes,
//! LF or CRLF line endings. Written by hand to show a parser as an explicit state machine;
//! a real project would normally use the `csv` crate.

use thiserror::Error;

/// Parse error with the 1-based line where it was detected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CsvError {
    /// A quote appeared in the middle of an unquoted field, or text followed a closing quote.
    #[error("line {0}: unexpected quote")]
    StrayQuote(usize),
    /// End of input inside a quoted field.
    #[error("line {0}: unterminated quoted field")]
    Unterminated(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    FieldStart,
    Unquoted,
    Quoted,
    QuoteInQuoted, // saw `"` inside quotes: either an escape (`""`) or the closing quote
}

/// Parses CSV text into records. Empty lines are skipped.
///
/// # Errors
/// [`CsvError`] with a line number.
pub fn parse(input: &str) -> Result<Vec<Vec<String>>, CsvError> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut state = State::FieldStart;
    let mut line = 1;
    let mut chars = input.chars().peekable();
    let end_record =
        |record: &mut Vec<String>, field: &mut String, records: &mut Vec<Vec<String>>| {
            record.push(std::mem::take(field));
            let r = std::mem::take(record);
            if !(r.len() == 1 && r[0].is_empty()) {
                records.push(r);
            }
        };
    while let Some(c) = chars.next() {
        // Normalize CRLF to LF outside of quoted fields.
        if c == '\r' && chars.peek() == Some(&'\n') && state != State::Quoted {
            continue;
        }
        state = match (state, c) {
            (State::FieldStart, '"') => State::Quoted,
            (State::FieldStart | State::Unquoted | State::QuoteInQuoted, ',') => {
                record.push(std::mem::take(&mut field));
                State::FieldStart
            }
            (State::FieldStart | State::Unquoted | State::QuoteInQuoted, '\n') => {
                end_record(&mut record, &mut field, &mut records);
                line += 1;
                State::FieldStart
            }
            (State::Unquoted, '"') => return Err(CsvError::StrayQuote(line)),
            (State::FieldStart | State::Unquoted, c) => {
                field.push(c);
                State::Unquoted
            }
            (State::Quoted, '"') => State::QuoteInQuoted,
            (State::Quoted, c) => {
                if c == '\n' {
                    line += 1;
                }
                field.push(c);
                State::Quoted
            }
            (State::QuoteInQuoted, '"') => {
                field.push('"');
                State::Quoted
            }
            (State::QuoteInQuoted, _) => return Err(CsvError::StrayQuote(line)),
        };
    }
    match state {
        State::Quoted => return Err(CsvError::Unterminated(line)),
        _ if !field.is_empty() || !record.is_empty() => {
            end_record(&mut record, &mut field, &mut records);
        }
        _ => {}
    }
    Ok(records)
}

/// Formats one record, quoting fields that contain `,`, `"`, CR or LF.
#[must_use]
pub fn write_record<S: AsRef<str>>(fields: &[S]) -> String {
    let mut out = String::new();
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let f = f.as_ref();
        if f.contains([',', '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&f.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(f);
        }
    }
    out.push('\n');
    out
}

/// Neutralizes spreadsheet formula injection ("CSV injection", OWASP): a cell starting with
/// `=`, `+`, `-`, `@`, tab or CR may be executed as a formula when the file is opened in a
/// spreadsheet. Prefixing `'` makes it text. Only for exports meant for spreadsheets: it
/// changes the data.
#[must_use]
pub fn spreadsheet_safe(field: &str) -> String {
    if field.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{field}")
    } else {
        field.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(fields: &[&str]) -> Vec<String> {
        fields.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_quoted_fields() {
        let input = "name,note\r\n\"Doe, Jane\",\"said \"\"hi\"\"\nthen left\"\n\nplain,\n";
        assert_eq!(
            parse(input).unwrap(),
            [
                rec(&["name", "note"]),
                rec(&["Doe, Jane", "said \"hi\"\nthen left"]),
                rec(&["plain", ""])
            ]
        );
        assert_eq!(
            parse("a,b").unwrap(),
            [rec(&["a", "b"])],
            "no trailing newline"
        );
        assert_eq!(parse("").unwrap(), Vec::<Vec<String>>::new());
    }

    #[test]
    fn errors_have_lines() {
        assert_eq!(parse("ok\nab\"c\n"), Err(CsvError::StrayQuote(2)));
        assert_eq!(parse("\"x\"y\n"), Err(CsvError::StrayQuote(1)));
        assert_eq!(
            parse("a\n\"open\nstill open"),
            Err(CsvError::Unterminated(3))
        );
    }

    #[test]
    fn formula_injection_guard() {
        assert_eq!(spreadsheet_safe("=HYPERLINK(\"x\")"), "'=HYPERLINK(\"x\")");
        assert_eq!(spreadsheet_safe("Jane"), "Jane");
    }
}
