//! The pipeline description (JSON), exactly as the user writes it. [`crate::plan`] validates it.

use crate::value::Type;
use serde::Deserialize;
use std::path::PathBuf;

/// Input/output file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// RFC 4180 CSV with a header row.
    Csv,
    /// One JSON object per line.
    Ndjson,
}

/// A whole pipeline: `read → parse → derive → filter → (aggregate | select) → write`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    /// Source.
    pub input: Input,
    /// Columns to read, with types. Other input columns are ignored.
    pub schema: Vec<Column>,
    /// Computed columns, in order (each may use earlier ones).
    #[serde(default)]
    pub derive: Vec<Derive>,
    /// Conditions, all of which must hold (AND).
    #[serde(default)]
    pub filter: Vec<Condition>,
    /// Group and aggregate instead of emitting rows.
    pub aggregate: Option<Aggregate>,
    /// Columns to emit in row mode (default: all schema and derived columns).
    pub select: Option<Vec<String>>,
    /// Destination.
    pub output: Output,
    /// Error budget.
    #[serde(default)]
    pub errors: Errors,
    /// Execution tuning.
    #[serde(default)]
    pub execution: Execution,
}

/// Source file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// Path.
    pub path: PathBuf,
    /// Format.
    pub format: Format,
    /// CSV delimiter (one ASCII character, default `,`).
    #[serde(default = "comma")]
    pub delimiter: char,
}

fn comma() -> char {
    ','
}

/// A typed input column.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// Header name (CSV) or key (NDJSON).
    pub name: String,
    /// Type.
    #[serde(rename = "type")]
    pub ty: Type,
    /// Empty/absent allowed (becomes null).
    #[serde(default)]
    pub nullable: bool,
}

/// Arithmetic operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArithOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/` (always float)
    Div,
}

/// An operand: a column name or a numeric literal.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Operand {
    /// Integer literal.
    Int(i64),
    /// Float literal.
    Float(f64),
    /// Column name.
    Column(String),
}

/// `name = left op right`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derive {
    /// New column.
    pub name: String,
    /// Operator.
    pub op: ArithOp,
    /// Left operand.
    pub left: Operand,
    /// Right operand.
    pub right: Operand,
}

/// Comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CmpOp {
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// Value is null (no `value`).
    IsNull,
    /// Value is not null (no `value`).
    NotNull,
    /// Text contains `value`.
    Contains,
    /// Equals one of `value` (an array).
    In,
}

/// `column op value`. Comparisons with null are false (SQL-like), except `is_null`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// Column (input or derived).
    pub column: String,
    /// Operator.
    pub op: CmpOp,
    /// Literal (JSON); an array for `in`; absent for `is_null`/`not_null`.
    pub value: Option<serde_json::Value>,
}

/// Aggregate function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AggFn {
    /// Rows (no column) or non-null values (with a column).
    Count,
    /// Sum of a numeric column (int sums are exact and overflow-checked).
    Sum,
    /// Minimum.
    Min,
    /// Maximum.
    Max,
    /// Arithmetic mean of a numeric column.
    Mean,
}

/// One output metric.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    /// Output column name.
    pub name: String,
    /// Function.
    #[serde(rename = "fn")]
    pub func: AggFn,
    /// Input column (optional only for `count`).
    pub column: Option<String>,
}

/// `GROUP BY` with metrics.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aggregate {
    /// Grouping columns (int, bool or string; empty = one global group).
    #[serde(default)]
    pub group_by: Vec<String>,
    /// Metrics.
    pub metrics: Vec<Metric>,
    /// Abort if the number of distinct groups exceeds this (memory guard).
    #[serde(default = "default_max_groups")]
    pub max_groups: usize,
}

fn default_max_groups() -> usize {
    1_000_000
}

/// Destination file (written atomically).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    /// Path.
    pub path: PathBuf,
    /// Format.
    pub format: Format,
}

/// Error budget.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Errors {
    /// Abort when more records than this are rejected (0 = fail on the first).
    #[serde(default)]
    pub max_rejects: u64,
    /// NDJSON file receiving each rejected record (line, reason, raw content).
    pub rejects_path: Option<PathBuf>,
}

/// Execution tuning.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Execution {
    /// Worker threads (0 = available parallelism).
    #[serde(default)]
    pub workers: usize,
    /// Records per batch.
    #[serde(default = "default_batch")]
    pub batch_rows: usize,
    /// Maximum batches in flight between reader and writer (memory bound and backpressure).
    #[serde(default = "default_window")]
    pub max_in_flight: usize,
    /// Longer records are rejected. NDJSON lines are skipped without being buffered; CSV records
    /// are checked after the CSV reader has buffered them (see LIMITATIONS.md).
    #[serde(default = "default_max_record")]
    pub max_record_bytes: usize,
}

fn default_batch() -> usize {
    4096
}
fn default_window() -> usize {
    16
}
fn default_max_record() -> usize {
    1 << 20
}

impl Default for Execution {
    fn default() -> Self {
        Self {
            workers: 0,
            batch_rows: default_batch(),
            max_in_flight: default_window(),
            max_record_bytes: default_max_record(),
        }
    }
}
