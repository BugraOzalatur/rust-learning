//! Telemetry building blocks used in `docs/30-production`:
//!
//! - [`logging`]: one place that configures structured logs (JSON in production, human-readable
//!   in development), with the filter taken from `RUST_LOG`.
//! - [`histogram`]: a fixed-bucket latency histogram that can be updated from many threads
//!   without locks and rendered in the Prometheus text format.
//!
//! Both are deliberately small. Real services usually add `tracing-opentelemetry` for distributed
//! traces and a metrics library; the chapter explains when.

pub mod histogram;
pub mod logging;
