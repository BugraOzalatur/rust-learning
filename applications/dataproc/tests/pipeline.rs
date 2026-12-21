//! End-to-end runs on real files, checked against an independent reference implementation.

use dataproc::engine::RunError;
use dataproc::plan::{Plan, PlanError};
use dataproc::spec::Spec;
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn run(spec: &Value) -> Result<dataproc::engine::Stats, RunError> {
    let spec: Spec = serde_json::from_value(spec.clone()).expect("spec shape");
    dataproc::engine::run(&Plan::compile(&spec).expect("valid plan"))
}

fn make_sales(dir: &Path, name: &str, rows: u64, ndjson: bool, bad_every: u64) -> String {
    let path = dir.join(name);
    let mut f = std::fs::File::create(&path).expect("create");
    dataproc::synth::write_sales(&mut f, rows, ndjson, bad_every, 7).expect("gen");
    path.to_str().expect("utf8 path").to_owned()
}

fn sales_schema() -> Value {
    json!([
        {"name": "id", "type": "int"}, {"name": "region", "type": "string"},
        {"name": "product", "type": "string"}, {"name": "qty", "type": "int"},
        {"name": "price", "type": "float"}, {"name": "day", "type": "string"}
    ])
}

/// The generator's well-formed CSV rows, parsed by hand (it never quotes).
struct Sale {
    id: i64,
    region: String,
    qty: i64,
    price: f64,
}

fn reference_rows(csv_path: &str) -> (Vec<Sale>, usize) {
    let text = std::fs::read_to_string(csv_path).expect("read");
    let (mut ok, mut bad) = (Vec::new(), 0);
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let parsed = (f.len() == 6)
            .then(|| {
                Some(Sale {
                    id: f[0].parse().ok()?,
                    region: f[1].to_owned(),
                    qty: f[3].parse().ok()?,
                    price: f[4].parse().ok()?,
                })
            })
            .flatten();
        match parsed {
            Some(s) => ok.push(s),
            None => bad += 1,
        }
    }
    (ok, bad)
}

fn row_spec(
    input: &str,
    output: &str,
    rejects: &str,
    workers: usize,
    batch: usize,
    window: usize,
) -> Value {
    json!({
        "input": {"path": input, "format": "csv"},
        "schema": sales_schema(),
        "derive": [{"name": "revenue", "op": "mul", "left": "qty", "right": "price"}],
        "filter": [{"column": "region", "op": "in", "value": ["north", "south"]}, {"column": "revenue", "op": "ge", "value": 100}],
        "select": ["id", "region", "revenue"],
        "output": {"path": output, "format": "csv"},
        "errors": {"max_rejects": 100_000, "rejects_path": rejects},
        "execution": {"workers": workers, "batch_rows": batch, "max_in_flight": window}
    })
}

#[test]
fn row_output_matches_the_reference_for_any_parallelism() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = make_sales(dir.path(), "sales.csv", 20_000, false, 97);
    let p = |n: &str| dir.path().join(n).to_str().expect("utf8").to_owned();

    let s1 = run(&row_spec(&input, &p("a.csv"), &p("a.rej"), 1, 4096, 4)).expect("sequential");
    let s8 = run(&row_spec(&input, &p("b.csv"), &p("b.rej"), 8, 7, 3)).expect("parallel");
    let (a, b) = (
        std::fs::read(p("a.csv")).expect("a"),
        std::fs::read(p("b.csv")).expect("b"),
    );
    assert_eq!(
        a, b,
        "output must not depend on workers, batch size or window"
    );
    assert_eq!(
        std::fs::read(p("a.rej")).expect("a"),
        std::fs::read(p("b.rej")).expect("b"),
        "rejects in input order"
    );

    let (sales, bad) = reference_rows(&input);
    let mut expected = String::from("id,region,revenue\n");
    for s in &sales {
        #[expect(
            clippy::cast_precision_loss,
            reason = "the engine multiplies int by float in f64 too"
        )]
        let revenue = s.qty as f64 * s.price;
        if (s.region == "north" || s.region == "south") && revenue >= 100.0 {
            expected.push_str(&format!("{},{},{revenue}\n", s.id, s.region));
        }
    }
    assert_eq!(String::from_utf8(b).expect("utf8"), expected);

    assert_eq!((s8.records_read, s8.records_rejected), (20_000, bad as u64));
    assert_eq!(s8.records_rejected, 20_000 / 97);
    assert_eq!(
        s8.records_rejected + s8.records_filtered + s8.rows_out,
        s8.records_read
    );
    assert!(
        s8.peak_in_flight <= 3,
        "window bound: {}",
        s8.peak_in_flight
    );
    assert_eq!((s1.rows_out, s8.workers), (s8.rows_out, 8));
}

fn agg_spec(input: &str, format: &str, output: &str, workers: usize) -> Value {
    json!({
        "input": {"path": input, "format": format},
        "schema": sales_schema(),
        "aggregate": {"group_by": ["region"], "metrics": [
            {"name": "orders", "fn": "count"}, {"name": "units", "fn": "sum", "column": "qty"},
            {"name": "gross", "fn": "sum", "column": "price"}, {"name": "cheapest", "fn": "min", "column": "price"},
            {"name": "dearest", "fn": "max", "column": "price"}, {"name": "avg_qty", "fn": "mean", "column": "qty"}]},
        "output": {"path": output, "format": "ndjson"},
        "errors": {"max_rejects": 1_000_000},
        "execution": {"workers": workers, "batch_rows": 500}
    })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn aggregation_matches_the_reference_for_csv_and_ndjson_input() {
    let dir = tempfile::tempdir().expect("tempdir");
    let csv = make_sales(dir.path(), "s.csv", 50_000, false, 211);
    let nd = make_sales(dir.path(), "s.ndjson", 50_000, true, 211);
    let (sales, _) = reference_rows(&csv);
    // region → (count, units, gross, min, max)
    let mut want: BTreeMap<String, (i64, i64, f64, f64, f64)> = BTreeMap::new();
    for s in &sales {
        let e = want
            .entry(s.region.clone())
            .or_insert((0, 0, 0.0, f64::MAX, f64::MIN));
        e.0 += 1;
        e.1 += s.qty;
        e.2 += s.price;
        e.3 = e.3.min(s.price);
        e.4 = e.4.max(s.price);
    }
    for (input, format, out) in [(&csv, "csv", "a.ndjson"), (&nd, "ndjson", "b.ndjson")] {
        let out = dir.path().join(out);
        let stats = run(&agg_spec(input, format, out.to_str().expect("utf8"), 6)).expect("run");
        assert_eq!(stats.rows_out, 8);
        let got: Vec<Value> = std::fs::read_to_string(&out)
            .expect("read")
            .lines()
            .map(|l| serde_json::from_str(l).expect("json"))
            .collect();
        let regions: Vec<&str> = got
            .iter()
            .map(|g| g["region"].as_str().expect("region"))
            .collect();
        assert_eq!(
            regions,
            want.keys().map(String::as_str).collect::<Vec<_>>(),
            "sorted by key"
        );
        for g in &got {
            let w = &want[g["region"].as_str().expect("region")];
            assert_eq!(
                (g["orders"].as_i64(), g["units"].as_i64()),
                (Some(w.0), Some(w.1)),
                "{format}: integers exact"
            );
            assert!(
                close(g["gross"].as_f64().expect("f"), w.2),
                "{format}: {} vs {}",
                g["gross"],
                w.2
            );
            assert_eq!(
                (g["cheapest"].as_f64(), g["dearest"].as_f64()),
                (Some(w.3), Some(w.4))
            );
            #[expect(clippy::cast_precision_loss, reason = "reference mean")]
            let mean = w.1 as f64 / w.0 as f64;
            assert!(close(g["avg_qty"].as_f64().expect("f"), mean));
        }
    }
}

#[test]
fn reject_budget_aborts_without_touching_the_previous_output() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = make_sales(dir.path(), "s.csv", 1000, false, 10);
    let out = dir.path().join("out.csv");
    let rej = dir.path().join("rejects.ndjson");
    std::fs::write(&out, "previous result\n").expect("seed output");
    let mut spec = row_spec(
        &input,
        out.to_str().expect("utf8"),
        rej.to_str().expect("utf8"),
        4,
        50,
        4,
    );
    spec["errors"]["max_rejects"] = json!(5);
    let err = run(&spec).expect_err("budget exceeded");
    assert!(
        matches!(err, RunError::TooManyRejects { limit: 5, .. }),
        "{err}"
    );
    assert!(err.to_string().contains("rejects.ndjson"));
    assert_eq!(
        std::fs::read_to_string(&out).expect("read"),
        "previous result\n",
        "output replaced only on success"
    );
    let rejects: Vec<Value> = std::fs::read_to_string(&rej)
        .expect("rejects")
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect();
    assert!(
        rejects.len() >= 6,
        "the rejects that broke the budget are kept: {}",
        rejects.len()
    );
    assert_eq!(
        rejects[0]["line"], 11,
        "id 10 is on line 11 (after the header)"
    );
    assert_eq!(rejects[0]["reason"], "column \"price\": missing value");
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .expect("ls")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temporary files are cleaned up");
}

#[test]
fn quoting_line_numbers_and_reasons_survive_the_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("in.csv");
    std::fs::write(&input, "name,n,note\n\"Smith, J\",1,\"two\nlines\"\nbad,x,y\n\"quote \"\"q\"\"\",3,ok\nshort,4\n,5,empty name\n").expect("write");
    let out = dir.path().join("out.csv");
    let rej = dir.path().join("rej.ndjson");
    let spec = json!({
        "input": {"path": input, "format": "csv"},
        "schema": [{"name": "name", "type": "string"}, {"name": "n", "type": "int"}, {"name": "note", "type": "string"}],
        "derive": [{"name": "half", "op": "div", "left": "n", "right": 2}],
        "output": {"path": out, "format": "csv"},
        "errors": {"max_rejects": 10, "rejects_path": rej}
    });
    let s = run(&spec).expect("run");
    assert_eq!((s.records_read, s.records_rejected, s.rows_out), (5, 3, 2));
    assert_eq!(
        std::fs::read_to_string(&out).expect("out"),
        "name,n,note,half\n\"Smith, J\",1,\"two\nlines\",0.5\n\"quote \"\"q\"\"\",3,ok,1.5\n"
    );
    let rejects: Vec<(i64, String)> = std::fs::read_to_string(&rej)
        .expect("rej")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).expect("json"))
        .map(|v| {
            (
                v["line"].as_i64().expect("line"),
                v["reason"].as_str().expect("reason").to_owned(),
            )
        })
        .collect();
    assert_eq!(
        rejects,
        [
            (4, "column \"n\": expected Int, got \"x\"".to_owned()),
            (6, "expected 3 fields, found 2".to_owned()),
            (7, "column \"name\": missing value".to_owned()),
        ],
        "line numbers count the embedded newline"
    );
}

#[test]
fn input_problems_fail_fast_and_spec_problems_are_listed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("in.csv");
    std::fs::write(&input, "a,b\n1,2\n").expect("write");
    let spec = json!({
        "input": {"path": input, "format": "csv"},
        "schema": [{"name": "a", "type": "int"}, {"name": "c", "type": "int"}, {"name": "d", "type": "int"}],
        "output": {"path": dir.path().join("o.csv"), "format": "csv"}
    });
    let err = run(&spec).expect_err("missing columns");
    assert_eq!(err.to_string(), "input: CSV header lacks column(s): c, d");
    let mut missing = spec;
    missing["input"]["path"] = json!(dir.path().join("nope.csv"));
    assert!(matches!(run(&missing), Err(RunError::Io { .. })));
    assert!(!dir.path().join("o.csv").exists());

    let bad: Spec = serde_json::from_value(json!({
        "input": {"path": "x", "format": "csv", "delimiter": "é"},
        "schema": [],
        "select": ["ghost"],
        "output": {"path": "x", "format": "csv"},
        "execution": {"batch_rows": 0}
    }))
    .expect("shape");
    let PlanError(problems) = Plan::compile(&bad).expect_err("invalid");
    assert_eq!(problems.len(), 5, "{problems:#?}");
    let unknown = serde_json::from_value::<Spec>(
        json!({"input": {"path": "x", "format": "csv"}, "schema": [], "output": {"path": "y", "format": "csv"}, "colour": 1}),
    );
    assert!(unknown.is_err(), "unknown spec fields are rejected");
}

/// Regression: an NDJSON line without a newline used to be buffered without limit.
#[test]
fn oversized_records_are_rejected_without_buffering_them() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("in.ndjson");
    let huge = format!("{{\"k\":1,\"pad\":\"{}\"}}", "x".repeat(200_000));
    let content = format!("{{\"k\":1}}\n{huge}\n{{\"k\":2}}\n{}", "y".repeat(5000));
    std::fs::write(&input, &content).expect("write");
    let out = dir.path().join("o.ndjson");
    let rej = dir.path().join("r.ndjson");
    let spec = json!({
        "input": {"path": input, "format": "ndjson"},
        "schema": [{"name": "k", "type": "int"}],
        "output": {"path": out, "format": "ndjson"},
        "errors": {"max_rejects": 5, "rejects_path": rej},
        "execution": {"workers": 2, "batch_rows": 2, "max_record_bytes": 1024}
    });
    let s = run(&spec).expect("run");
    assert_eq!((s.records_read, s.records_rejected, s.rows_out), (4, 2, 2));
    assert_eq!(
        std::fs::read_to_string(&out).expect("out"),
        "{\"k\":1}\n{\"k\":2}\n"
    );
    let reasons: Vec<String> = std::fs::read_to_string(&rej)
        .expect("rej")
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).expect("json")["reason"]
                .as_str()
                .expect("reason")
                .to_owned()
        })
        .collect();
    let huge_len = huge.len() + 1; // with its newline
    assert_eq!(
        reasons[0],
        format!("record is {huge_len} bytes, more than max_record_bytes (1024)")
    );
    assert_eq!(
        reasons[1], "record is 5000 bytes, more than max_record_bytes (1024)",
        "last line, no newline"
    );
    assert_eq!(s.bytes_read, content.len() as u64);
}

#[test]
fn group_cardinality_guard_aborts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = make_sales(dir.path(), "s.csv", 2000, false, 0);
    let out = dir.path().join("o.ndjson");
    let spec = json!({
        "input": {"path": input, "format": "csv"},
        "schema": sales_schema(),
        "aggregate": {"group_by": ["id"], "metrics": [{"name": "n", "fn": "count"}], "max_groups": 100},
        "output": {"path": out, "format": "ndjson"},
        "execution": {"workers": 3, "batch_rows": 64}
    });
    assert!(matches!(run(&spec), Err(RunError::TooManyGroups(100))));
    assert!(!out.exists());
}

#[test]
fn ndjson_output_is_valid_json_per_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = make_sales(dir.path(), "s.ndjson", 300, true, 0);
    let out = dir.path().join("o.ndjson");
    let spec = json!({
        "input": {"path": input, "format": "ndjson"},
        "schema": sales_schema(),
        "filter": [{"column": "qty", "op": "gt", "value": 15}],
        "select": ["id", "product", "qty"],
        "output": {"path": out, "format": "ndjson"},
        "execution": {"workers": 2, "batch_rows": 16}
    });
    let s = run(&spec).expect("run");
    let lines: Vec<Value> = std::fs::read_to_string(&out)
        .expect("read")
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid JSON line"))
        .collect();
    assert_eq!(lines.len() as u64, s.rows_out);
    assert!(
        lines
            .iter()
            .all(|l| l["qty"].as_i64().is_some_and(|q| q > 15)
                && l.as_object().is_some_and(|o| o.len() == 3))
    );
    let ids: Vec<i64> = lines
        .iter()
        .map(|l| l["id"].as_i64().expect("id"))
        .collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "input order preserved");
}

// ANCHOR: differential_proptest
proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Any data, batch size, worker count and window: the output equals a sequential filter.
    #[test]
    fn parallel_output_equals_sequential_semantics(
        rows in proptest::collection::vec((-1000i64..1000, proptest::option::of("[a-z ,\"]{0,6}")), 0..300),
        workers in 1usize..6, batch in 1usize..9, window in 1usize..5,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let input = dir.path().join("in.csv");
        let mut w = csv::Writer::from_path(&input).expect("csv");
        w.write_record(["k", "s"]).expect("header");
        for (k, s) in &rows {
            w.write_record([k.to_string(), s.clone().unwrap_or_default()]).expect("row");
        }
        w.flush().expect("flush");
        let out = dir.path().join("out.csv");
        let spec = json!({
            "input": {"path": input, "format": "csv"},
            "schema": [{"name": "k", "type": "int"}, {"name": "s", "type": "string", "nullable": true}],
            "filter": [{"column": "k", "op": "ge", "value": 0}],
            "output": {"path": out, "format": "csv"},
            "execution": {"workers": workers, "batch_rows": batch, "max_in_flight": window}
        });
        run(&spec).expect("run");
        let mut expected = csv::Writer::from_writer(Vec::new());
        expected.write_record(["k", "s"]).expect("header");
        for (k, s) in rows.iter().filter(|(k, _)| *k >= 0) {
            expected.write_record([k.to_string(), s.clone().unwrap_or_default()]).expect("row");
        }
        let expected = expected.into_inner().expect("bytes");
        prop_assert_eq!(std::fs::read(&out).expect("out"), expected);
    }
}
// ANCHOR_END: differential_proptest
