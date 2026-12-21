//! Production application C: a streaming, parallel data processing engine.
//!
//! A JSON [`spec::Spec`] describes `read (CSV | NDJSON) → parse with a typed schema → derive →
//! filter → aggregate or project → write (CSV | NDJSON)`. [`plan::Plan::compile`] validates it,
//! [`engine::run`] executes it with bounded memory, a reject budget and atomic output.
//! See `ARCHITECTURE.md`.

pub mod engine;
pub mod plan;
pub mod spec;
pub mod synth;
pub mod value;

/// Parses and compiles a spec, then runs it.
///
/// # Errors
/// Spec errors (all problems listed) or run errors.
pub fn run_spec(json: &str) -> anyhow::Result<engine::Stats> {
    let spec: spec::Spec = serde_json::from_str(json)?;
    let plan = plan::Plan::compile(&spec)?;
    Ok(engine::run(&plan)?)
}
