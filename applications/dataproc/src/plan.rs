//! Validated, index-resolved pipeline ([`Plan::compile`]) and per-row evaluation: parsing,
//! derivation, filtering, projection and aggregation.

use crate::spec::{AggFn, ArithOp, CmpOp, Execution, Format, Operand, Spec};
use crate::value::{FieldError, Type, Value};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;

/// Every problem found in a spec.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid pipeline spec:\n  - {}", .0.join("\n  - "))]
pub struct PlanError(pub Vec<String>);

/// An operand resolved to a column index or a literal.
#[derive(Debug, Clone, PartialEq)]
pub enum Opnd {
    /// Column index in the row.
    Col(usize),
    /// Literal.
    Lit(Value),
}

/// A derived column.
#[derive(Debug, Clone)]
pub struct DerivePlan {
    /// Name (for error messages).
    pub name: String,
    /// Operator.
    pub op: ArithOp,
    /// Left.
    pub left: Opnd,
    /// Right.
    pub right: Opnd,
    /// Result type: `Int` only for `+ - *` on two ints.
    pub ty: Type,
}

/// A filter condition with a typed literal.
#[derive(Debug, Clone)]
pub struct FilterPlan {
    /// Column index.
    pub col: usize,
    /// Operator.
    pub op: CmpOp,
    /// Literals (one, several for `in`, none for null checks).
    pub values: Vec<Value>,
}

/// One aggregate metric.
#[derive(Debug, Clone)]
pub struct MetricPlan {
    /// Function.
    pub func: AggFn,
    /// Input column and its type (`None`: `count` of rows).
    pub col: Option<(usize, Type)>,
}

/// What the pipeline emits.
#[derive(Debug, Clone)]
pub enum Mode {
    /// Rows, projected to these column indices.
    Rows(Vec<usize>),
    /// Groups.
    Aggregate {
        /// Grouping column indices.
        group_by: Vec<usize>,
        /// Metrics.
        metrics: Vec<MetricPlan>,
        /// Memory guard.
        max_groups: usize,
    },
}

/// A compiled pipeline.
#[derive(Debug, Clone)]
pub struct Plan {
    /// Input path.
    pub input: PathBuf,
    /// Input format.
    pub input_format: Format,
    /// CSV delimiter byte.
    pub delimiter: u8,
    /// Schema: name, type, nullable (row positions `0..schema.len()`).
    pub schema: Vec<(String, Type, bool)>,
    /// Derived columns (row positions after the schema).
    pub derives: Vec<DerivePlan>,
    /// Filters (AND).
    pub filters: Vec<FilterPlan>,
    /// Output mode.
    pub mode: Mode,
    /// Output column names.
    pub output_names: Vec<String>,
    /// Output path.
    pub output: PathBuf,
    /// Output format.
    pub output_format: Format,
    /// Rejected records allowed before aborting.
    pub max_rejects: u64,
    /// Rejects file.
    pub rejects_path: Option<PathBuf>,
    /// Tuning (workers resolved to ≥ 1).
    pub execution: Execution,
}

fn index(names: &[String], n: &str) -> Option<usize> {
    names.iter().position(|x| x == n)
}

fn literal(v: &serde_json::Value, ty: Type) -> Option<Value> {
    match ty {
        Type::Int | Type::Float => {
            if let Some(i) = v.as_i64() {
                Some(Value::Int(i))
            } else {
                v.as_f64().filter(|f| f.is_finite()).map(Value::Float)
            }
        }
        Type::Bool => v.as_bool().map(Value::Bool),
        Type::String => v.as_str().map(|s| Value::Str(s.to_owned())),
    }
}

impl Plan {
    /// Validates `spec` and resolves names to positions.
    ///
    /// # Errors
    /// [`PlanError`] listing every problem.
    #[expect(
        clippy::too_many_lines,
        reason = "one linear validation pass reads best in one place"
    )]
    pub fn compile(spec: &Spec) -> Result<Self, PlanError> {
        let mut errs = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut types: Vec<Type> = Vec::new();

        if spec.schema.is_empty() {
            errs.push("schema: at least one column is required".to_owned());
        }
        for c in &spec.schema {
            if names.contains(&c.name) {
                errs.push(format!("schema: duplicate column {:?}", c.name));
            }
            names.push(c.name.clone());
            types.push(c.ty);
        }
        let delimiter = u8::try_from(spec.input.delimiter).ok().filter(u8::is_ascii);
        if delimiter.is_none() {
            errs.push("input.delimiter: must be one ASCII character".to_owned());
        }

        let mut derives = Vec::new();
        for d in &spec.derive {
            let mut resolve = |o: &Operand| -> Option<(Opnd, Type)> {
                match o {
                    Operand::Int(i) => Some((Opnd::Lit(Value::Int(*i)), Type::Int)),
                    Operand::Float(f) if f.is_finite() => {
                        Some((Opnd::Lit(Value::Float(*f)), Type::Float))
                    }
                    Operand::Float(_) => {
                        errs.push(format!("derive {:?}: literal must be finite", d.name));
                        None
                    }
                    Operand::Column(c) => match index(&names, c) {
                        Some(i) if types[i].is_numeric() => Some((Opnd::Col(i), types[i])),
                        Some(_) => {
                            errs.push(format!("derive {:?}: column {c:?} is not numeric", d.name));
                            None
                        }
                        None => {
                            errs.push(format!("derive {:?}: unknown column {c:?}", d.name));
                            None
                        }
                    },
                }
            };
            let (l, r) = (resolve(&d.left), resolve(&d.right));
            if names.contains(&d.name) {
                errs.push(format!("derive: column {:?} already exists", d.name));
            }
            if let (Some((left, lt)), Some((right, rt))) = (l, r) {
                let ty = if d.op != ArithOp::Div && lt == Type::Int && rt == Type::Int {
                    Type::Int
                } else {
                    Type::Float
                };
                derives.push(DerivePlan {
                    name: d.name.clone(),
                    op: d.op,
                    left,
                    right,
                    ty,
                });
                types.push(ty);
            } else {
                types.push(Type::Float);
            }
            names.push(d.name.clone());
        }

        let mut filters = Vec::new();
        for f in &spec.filter {
            let Some(col) = index(&names, &f.column) else {
                errs.push(format!("filter: unknown column {:?}", f.column));
                continue;
            };
            let ty = types[col];
            let values = match (f.op, &f.value) {
                (CmpOp::IsNull | CmpOp::NotNull, None) => Some(Vec::new()),
                (CmpOp::IsNull | CmpOp::NotNull, Some(_)) => None,
                (CmpOp::In, Some(serde_json::Value::Array(items))) => {
                    items.iter().map(|v| literal(v, ty)).collect()
                }
                (CmpOp::Contains, Some(v)) if ty == Type::String => literal(v, ty).map(|v| vec![v]),
                (CmpOp::Contains, _) => None,
                (CmpOp::Lt | CmpOp::Le | CmpOp::Gt | CmpOp::Ge, _) if ty == Type::Bool => None,
                (CmpOp::In, _) => None,
                (_, Some(v)) => literal(v, ty).map(|v| vec![v]),
                (_, None) => None,
            };
            match values {
                Some(values) => filters.push(FilterPlan {
                    col,
                    op: f.op,
                    values,
                }),
                None => errs.push(format!(
                    "filter on {:?}: operator {:?} needs {} for a {:?} column",
                    f.column,
                    f.op,
                    match f.op {
                        CmpOp::IsNull | CmpOp::NotNull => "no value".to_owned(),
                        CmpOp::In => format!("an array of {ty:?} literals"),
                        CmpOp::Contains => "a string literal and a string column".to_owned(),
                        _ => format!("one {ty:?} literal (and an ordered type)"),
                    },
                    ty
                )),
            }
        }

        let (mode, output_names) = if let Some(agg) = &spec.aggregate {
            if spec.select.is_some() {
                errs.push(
                    "select: not allowed with aggregate (output columns are group_by + metrics)"
                        .to_owned(),
                );
            }
            let mut group_by = Vec::new();
            for g in &agg.group_by {
                match index(&names, g) {
                    Some(i) if types[i] == Type::Float => errs.push(format!(
                        "aggregate.group_by: float column {g:?} cannot be a group key"
                    )),
                    Some(i) => group_by.push(i),
                    None => errs.push(format!("aggregate.group_by: unknown column {g:?}")),
                }
            }
            if agg.metrics.is_empty() {
                errs.push("aggregate.metrics: at least one metric is required".to_owned());
            }
            let mut metrics = Vec::new();
            let mut out = agg.group_by.clone();
            for m in &agg.metrics {
                let col = match &m.column {
                    None if m.func == AggFn::Count => None,
                    None => {
                        errs.push(format!("metric {:?}: {:?} needs a column", m.name, m.func));
                        continue;
                    }
                    Some(c) => match index(&names, c) {
                        Some(i)
                            if matches!(m.func, AggFn::Sum | AggFn::Mean)
                                && !types[i].is_numeric() =>
                        {
                            errs.push(format!(
                                "metric {:?}: {:?} needs a numeric column, {c:?} is {:?}",
                                m.name, m.func, types[i]
                            ));
                            continue;
                        }
                        Some(i) => Some((i, types[i])),
                        None => {
                            errs.push(format!("metric {:?}: unknown column {c:?}", m.name));
                            continue;
                        }
                    },
                };
                if out.contains(&m.name) {
                    errs.push(format!("metric {:?}: duplicate output column", m.name));
                }
                out.push(m.name.clone());
                metrics.push(MetricPlan { func: m.func, col });
            }
            if agg.max_groups == 0 {
                errs.push("aggregate.max_groups: must be at least 1".to_owned());
            }
            (
                Mode::Aggregate {
                    group_by,
                    metrics,
                    max_groups: agg.max_groups,
                },
                out,
            )
        } else {
            let wanted = spec.select.clone().unwrap_or_else(|| names.clone());
            let mut cols = Vec::new();
            for s in &wanted {
                match index(&names, s) {
                    Some(i) => cols.push(i),
                    None => errs.push(format!("select: unknown column {s:?}")),
                }
            }
            if wanted.is_empty() {
                errs.push("select: at least one column is required".to_owned());
            }
            (Mode::Rows(cols), wanted)
        };

        let mut execution = spec.execution.clone();
        if execution.workers == 0 {
            execution.workers = std::thread::available_parallelism().map_or(1, usize::from);
        }
        if execution.batch_rows == 0
            || execution.max_in_flight == 0
            || execution.max_record_bytes == 0
        {
            errs.push(
                "execution: batch_rows, max_in_flight and max_record_bytes must be at least 1"
                    .to_owned(),
            );
        }
        if spec.output.path == spec.input.path {
            errs.push("output.path: must differ from input.path".to_owned());
        }
        if !errs.is_empty() {
            return Err(PlanError(errs));
        }
        Ok(Self {
            input: spec.input.path.clone(),
            input_format: spec.input.format,
            delimiter: delimiter.unwrap_or(b','),
            schema: spec
                .schema
                .iter()
                .map(|c| (c.name.clone(), c.ty, c.nullable))
                .collect(),
            derives,
            filters,
            mode,
            output_names,
            output: spec.output.path.clone(),
            output_format: spec.output.format,
            max_rejects: spec.errors.max_rejects,
            rejects_path: spec.errors.rejects_path.clone(),
            execution,
        })
    }

    /// Parses CSV fields (already mapped to schema order by `fields`) into a row.
    ///
    /// # Errors
    /// The first failing column and why.
    pub fn row_from_csv<'a>(
        &self,
        mut field: impl FnMut(usize) -> &'a [u8],
    ) -> Result<Vec<Value>, String> {
        let mut row = Vec::with_capacity(self.schema.len() + self.derives.len());
        for (i, (name, ty, nullable)) in self.schema.iter().enumerate() {
            row.push(
                crate::value::from_csv(field(i), *ty, *nullable)
                    .map_err(|e| field_error(name, &e))?,
            );
        }
        Ok(row)
    }

    /// Converts one NDJSON line into a row.
    ///
    /// # Errors
    /// Invalid JSON, a non-object, or the first failing column.
    pub fn row_from_json(&self, line: &[u8]) -> Result<Vec<Value>, String> {
        let v: serde_json::Value =
            serde_json::from_slice(line).map_err(|e| format!("invalid JSON: {e}"))?;
        let obj = v.as_object().ok_or("expected a JSON object")?;
        let mut row = Vec::with_capacity(self.schema.len() + self.derives.len());
        for (name, ty, nullable) in &self.schema {
            row.push(
                crate::value::from_json(obj.get(name), *ty, *nullable)
                    .map_err(|e| field_error(name, &e))?,
            );
        }
        Ok(row)
    }

    /// Appends derived columns.
    ///
    /// # Errors
    /// Integer overflow, division by zero or a non-finite float result.
    pub fn derive(&self, row: &mut Vec<Value>) -> Result<(), String> {
        for d in &self.derives {
            let get = |o: &Opnd| match o {
                Opnd::Col(i) => row[*i].clone(),
                Opnd::Lit(v) => v.clone(),
            };
            let (l, r) = (get(&d.left), get(&d.right));
            let v = match (&l, &r) {
                (Value::Null, _) | (_, Value::Null) => Value::Null,
                (Value::Int(a), Value::Int(b)) if d.ty == Type::Int => {
                    let r = match d.op {
                        ArithOp::Add => a.checked_add(*b),
                        ArithOp::Sub => a.checked_sub(*b),
                        ArithOp::Mul => a.checked_mul(*b),
                        ArithOp::Div => None, // typed Float at compile time
                    };
                    Value::Int(r.ok_or_else(|| format!("{}: integer overflow", d.name))?)
                }
                _ => {
                    let (a, b) = (
                        l.as_f64().unwrap_or(f64::NAN),
                        r.as_f64().unwrap_or(f64::NAN),
                    );
                    if d.op == ArithOp::Div && b == 0.0 {
                        return Err(format!("{}: division by zero", d.name));
                    }
                    let x = match d.op {
                        ArithOp::Add => a + b,
                        ArithOp::Sub => a - b,
                        ArithOp::Mul => a * b,
                        ArithOp::Div => a / b,
                    };
                    if !x.is_finite() {
                        return Err(format!("{}: result is not finite", d.name));
                    }
                    Value::Float(x)
                }
            };
            row.push(v);
        }
        Ok(())
    }

    /// True if the row passes every filter. Comparisons with null are false.
    #[must_use]
    pub fn keep(&self, row: &[Value]) -> bool {
        self.filters.iter().all(|f| {
            let v = &row[f.col];
            match f.op {
                CmpOp::IsNull => *v == Value::Null,
                CmpOp::NotNull => *v != Value::Null,
                CmpOp::Contains => matches!((v, &f.values[0]), (Value::Str(s), Value::Str(n)) if s.contains(n.as_str())),
                CmpOp::In => f.values.iter().any(|x| v.compare(x) == Some(Ordering::Equal)),
                op => v.compare(&f.values[0]).is_some_and(|o| match op {
                    CmpOp::Eq => o == Ordering::Equal,
                    CmpOp::Ne => o != Ordering::Equal,
                    CmpOp::Lt => o == Ordering::Less,
                    CmpOp::Le => o != Ordering::Greater,
                    CmpOp::Gt => o == Ordering::Greater,
                    CmpOp::Ge => o != Ordering::Less,
                    _ => false,
                }),
            }
        })
    }
}

fn field_error(name: &str, e: &FieldError) -> String {
    format!("column {name:?}: {e}")
}

// ---- aggregation ------------------------------------------------------------------------

/// A group key component (floats are excluded at compile time, so `Eq`/`Hash`/`Ord` are sound).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// Null sorts first.
    Null,
    /// Boolean.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Text.
    Str(String),
}

impl Key {
    fn of(v: &Value) -> Self {
        match v {
            Value::Bool(b) => Self::Bool(*b),
            Value::Int(i) => Self::Int(*i),
            Value::Str(s) => Self::Str(s.clone()),
            Value::Null | Value::Float(_) => Self::Null,
        }
    }
    fn value(self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(b),
            Self::Int(i) => Value::Int(i),
            Self::Str(s) => Value::Str(s),
        }
    }
}

/// Neumaier-compensated sum: error stays near one rounding regardless of the number of terms.
/// Merging partial sums from different workers is still order-dependent in the last bits.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CompensatedSum {
    sum: f64,
    c: f64,
}

impl CompensatedSum {
    /// Adds a term.
    pub fn add(&mut self, x: f64) {
        let t = self.sum + x;
        if self.sum.abs() >= x.abs() {
            self.c += (self.sum - t) + x;
        } else {
            self.c += (x - t) + self.sum;
        }
        self.sum = t;
    }
    /// Merges another partial sum.
    pub fn merge(&mut self, o: Self) {
        self.add(o.sum);
        self.c += o.c;
    }
    /// The compensated total.
    #[must_use]
    pub fn value(self) -> f64 {
        self.sum + self.c
    }
}

#[derive(Debug, Clone)]
enum Acc {
    Count(u64),
    SumInt(i128, bool),
    SumFloat(CompensatedSum, bool),
    MeanInt(i128, u64),
    MeanFloat(CompensatedSum, u64),
    Min(Option<Value>),
    Max(Option<Value>),
}

impl Acc {
    fn new(m: &MetricPlan) -> Self {
        let float = m.col.is_some_and(|(_, t)| t == Type::Float);
        match m.func {
            AggFn::Count => Self::Count(0),
            AggFn::Sum if float => Self::SumFloat(CompensatedSum::default(), false),
            AggFn::Sum => Self::SumInt(0, false),
            AggFn::Mean if float => Self::MeanFloat(CompensatedSum::default(), 0),
            AggFn::Mean => Self::MeanInt(0, 0),
            AggFn::Min => Self::Min(None),
            AggFn::Max => Self::Max(None),
        }
    }

    fn add(&mut self, v: Option<&Value>) {
        // `None`: count(*). Nulls are skipped by every function (SQL semantics).
        match (self, v) {
            (Self::Count(n), None) => *n += 1,
            (_, Some(Value::Null)) => {}
            (Self::Count(n), Some(_)) => *n += 1,
            (Self::SumInt(s, any), Some(Value::Int(i))) => {
                *s += i128::from(*i);
                *any = true;
            }
            (Self::SumFloat(s, any), Some(x)) => {
                s.add(x.as_f64().unwrap_or(0.0));
                *any = true;
            }
            (Self::MeanInt(s, n), Some(Value::Int(i))) => {
                *s += i128::from(*i);
                *n += 1;
            }
            (Self::MeanFloat(s, n), Some(x)) => {
                s.add(x.as_f64().unwrap_or(0.0));
                *n += 1;
            }
            (Self::Min(m), Some(x)) => pick(m, x, Ordering::Less),
            (Self::Max(m), Some(x)) => pick(m, x, Ordering::Greater),
            _ => {}
        }
    }

    fn merge(&mut self, o: Self) {
        match (self, o) {
            (Self::Count(a), Self::Count(b)) => *a += b,
            (Self::SumInt(a, x), Self::SumInt(b, y)) => {
                *a += b;
                *x |= y;
            }
            (Self::SumFloat(a, x), Self::SumFloat(b, y)) => {
                a.merge(b);
                *x |= y;
            }
            (Self::MeanInt(a, n), Self::MeanInt(b, m)) => {
                *a += b;
                *n += m;
            }
            (Self::MeanFloat(a, n), Self::MeanFloat(b, m)) => {
                a.merge(b);
                *n += m;
            }
            (Self::Min(a), Self::Min(Some(b))) => pick(a, &b, Ordering::Less),
            (Self::Max(a), Self::Max(Some(b))) => pick(a, &b, Ordering::Greater),
            _ => {}
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "a mean is a float")]
    fn finish(self) -> Result<Value, String> {
        Ok(match self {
            Self::Count(n) => Value::Int(i64::try_from(n).map_err(|_| "count overflows i64")?),
            Self::SumInt(_, false)
            | Self::SumFloat(_, false)
            | Self::MeanInt(_, 0)
            | Self::MeanFloat(_, 0) => Value::Null,
            Self::SumInt(s, true) => {
                Value::Int(i64::try_from(s).map_err(|_| "integer sum overflows i64")?)
            }
            Self::SumFloat(s, true) => Value::Float(s.value()),
            Self::MeanInt(s, n) => Value::Float(s as f64 / n as f64),
            Self::MeanFloat(s, n) => Value::Float(s.value() / n as f64),
            Self::Min(v) | Self::Max(v) => v.unwrap_or(Value::Null),
        })
    }
}

/// Keeps the better of `slot` and `x` (`Less` for min, `Greater` for max).
fn pick(slot: &mut Option<Value>, x: &Value, better: Ordering) {
    if slot
        .as_ref()
        .is_none_or(|cur| x.compare(cur) == Some(better))
    {
        *slot = Some(x.clone());
    }
}

/// Partial aggregation state of one worker (mergeable).
#[derive(Debug, Clone, Default)]
pub struct Groups {
    map: HashMap<Vec<Key>, Vec<Acc>>,
}

impl Groups {
    /// Distinct groups so far.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// True if no rows were added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Adds a row.
    pub fn add(&mut self, plan: &Plan, row: &[Value]) {
        let Mode::Aggregate {
            group_by, metrics, ..
        } = &plan.mode
        else {
            return;
        };
        let key: Vec<Key> = group_by.iter().map(|&i| Key::of(&row[i])).collect();
        let accs = self
            .map
            .entry(key)
            .or_insert_with(|| metrics.iter().map(Acc::new).collect());
        for (acc, m) in accs.iter_mut().zip(metrics) {
            acc.add(m.col.map(|(i, _)| &row[i]));
        }
    }

    /// Merges another worker's state.
    pub fn merge(&mut self, other: Self) {
        for (k, accs) in other.map {
            match self.map.get_mut(&k) {
                Some(mine) => mine.iter_mut().zip(accs).for_each(|(a, b)| a.merge(b)),
                None => {
                    self.map.insert(k, accs);
                }
            }
        }
    }

    /// Output rows, sorted by group key (deterministic).
    ///
    /// # Errors
    /// Integer overflow in a sum or count.
    pub fn finish(self) -> Result<Vec<Vec<Value>>, String> {
        let mut groups: Vec<_> = self.map.into_iter().collect();
        groups.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        groups
            .into_iter()
            .map(|(k, accs)| {
                let mut row: Vec<Value> = k.into_iter().map(Key::value).collect();
                for a in accs {
                    row.push(a.finish()?);
                }
                Ok(row)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn compile(v: serde_json::Value) -> Result<Plan, PlanError> {
        Plan::compile(&serde_json::from_value(v).expect("spec shape"))
    }

    fn base() -> serde_json::Value {
        json!({
            "input": {"path": "in.csv", "format": "csv"},
            "schema": [{"name": "a", "type": "int"}, {"name": "b", "type": "float", "nullable": true}, {"name": "s", "type": "string"}],
            "output": {"path": "out.csv", "format": "csv"}
        })
    }

    #[test]
    fn every_spec_problem_is_reported() {
        let mut v = base();
        v["derive"] = json!([{"name": "x", "op": "add", "left": "s", "right": 1}, {"name": "a", "op": "mul", "left": "a", "right": "nope"}]);
        v["filter"] = json!([{"column": "zz", "op": "eq", "value": 1}, {"column": "a", "op": "contains", "value": "1"}, {"column": "s", "op": "is_null", "value": 1}]);
        v["aggregate"] =
            json!({"group_by": ["b"], "metrics": [{"name": "m", "fn": "sum", "column": "s"}]});
        let PlanError(problems) = compile(v).expect_err("invalid");
        assert_eq!(problems.len(), 8, "{problems:#?}");
        assert!(
            problems
                .iter()
                .any(|p| p.contains("float column \"b\" cannot be a group key"))
        );
    }

    #[test]
    fn derive_types_overflow_and_division() {
        let mut v = base();
        v["derive"] = json!([
            {"name": "sum", "op": "add", "left": "a", "right": 1},
            {"name": "ratio", "op": "div", "left": "a", "right": "b"},
            {"name": "big", "op": "mul", "left": "a", "right": 4611686018427387904_i64}
        ]);
        let p = compile(v).expect("valid");
        assert_eq!(
            p.derives.iter().map(|d| d.ty).collect::<Vec<_>>(),
            [Type::Int, Type::Float, Type::Int]
        );
        let mut row = vec![Value::Int(1), Value::Float(4.0), Value::Str("x".into())];
        p.derive(&mut row).expect("ok");
        assert_eq!(
            &row[3..],
            [
                Value::Int(2),
                Value::Float(0.25),
                Value::Int(4_611_686_018_427_387_904)
            ]
        );
        let mut row = vec![Value::Int(2), Value::Null, Value::Str("x".into())];
        assert_eq!(p.derive(&mut row), Err("big: integer overflow".into()));
        let mut row = vec![Value::Int(0), Value::Float(0.0), Value::Str("x".into())];
        assert_eq!(p.derive(&mut row), Err("ratio: division by zero".into()));
        let mut row = vec![Value::Int(0), Value::Null, Value::Str("x".into())];
        p.derive(&mut row).expect("null propagates");
        assert_eq!(row[4], Value::Null);
    }

    #[test]
    fn filters_follow_sql_null_semantics() {
        let mut v = base();
        v["filter"] = json!([{"column": "b", "op": "ge", "value": 1}, {"column": "s", "op": "in", "value": ["x", "y"]}]);
        let p = compile(v).expect("valid");
        let row = |b: Value, s: &str| vec![Value::Int(0), b, Value::Str(s.into())];
        assert!(p.keep(&row(Value::Float(1.0), "x")));
        assert!(!p.keep(&row(Value::Float(0.5), "x")));
        assert!(!p.keep(&row(Value::Null, "x")), "null compares false");
        assert!(!p.keep(&row(Value::Float(2.0), "z")));
        let mut v = base();
        v["filter"] = json!([{"column": "b", "op": "is_null"}, {"column": "s", "op": "contains", "value": "ell"}]);
        let p = compile(v).expect("valid");
        assert!(p.keep(&row(Value::Null, "hello")) && !p.keep(&row(Value::Float(1.0), "hello")));
    }

    #[test]
    fn aggregates_merge_across_partitions_and_skip_nulls() {
        let mut v = base();
        v["aggregate"] = json!({"group_by": ["s"], "metrics": [
            {"name": "n", "fn": "count"}, {"name": "nb", "fn": "count", "column": "b"},
            {"name": "sa", "fn": "sum", "column": "a"}, {"name": "sb", "fn": "sum", "column": "b"},
            {"name": "lo", "fn": "min", "column": "b"}, {"name": "hi", "fn": "max", "column": "a"},
            {"name": "ma", "fn": "mean", "column": "a"}]});
        let p = compile(v).expect("valid");
        let rows = [
            vec![
                Value::Int(i64::MAX),
                Value::Float(2.5),
                Value::Str("x".into()),
            ],
            vec![Value::Int(i64::MAX), Value::Null, Value::Str("x".into())],
            vec![Value::Int(-5), Value::Float(-1.0), Value::Str("y".into())],
        ];
        let (mut g1, mut g2) = (Groups::default(), Groups::default());
        g1.add(&p, &rows[0]);
        g2.add(&p, &rows[1]);
        g2.add(&p, &rows[2]);
        g1.merge(g2);
        // i64::MAX + i64::MAX overflows i64 even though the i128 accumulator holds it.
        assert_eq!(g1.clone().finish(), Err("integer sum overflows i64".into()));
        let mut g = Groups::default();
        g.add(&p, &rows[2]);
        g.add(&p, &[Value::Int(7), Value::Null, Value::Str("y".into())]);
        let out = g.finish().expect("ok");
        assert_eq!(
            out,
            [vec![
                Value::Str("y".into()),
                Value::Int(2),
                Value::Int(1),
                Value::Int(2),
                Value::Float(-1.0),
                Value::Float(-1.0),
                Value::Int(7),
                Value::Float(1.0)
            ]]
        );
    }

    #[test]
    fn compensated_sum_beats_naive_summation() {
        let mut c = CompensatedSum::default();
        let mut naive = 0.0;
        for x in [1e16, 1.0, -1e16].iter().cycle().take(3000) {
            c.add(*x);
            naive += x;
        }
        assert_eq!(c.value(), 1000.0);
        assert_ne!(naive, 1000.0, "the naive sum loses the small terms");
    }
}
