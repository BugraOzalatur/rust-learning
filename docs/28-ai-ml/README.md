# AI and Machine Learning

## Where Rust fits

Python dominates research and training. Rust is strong where models are **served and embedded**:
low-latency inference servers, on-device and edge inference, data preprocessing at scale,
tokenizers (Hugging Face's `tokenizers` is written in Rust), and as the safe systems layer under
Python (PyO3). Training large models in Rust is possible but has a much smaller ecosystem.

## Ecosystem

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate | Version | Role | Status |
|---|---|---|---|
| `candle-core` | 0.11.1 | Hugging Face's minimalist tensor/inference framework (CPU, CUDA, Metal) | orientation |
| `burn` | 0.22.1 stable (0.23 in pre-release) | Deep-learning framework with swappable backends; training and inference | orientation |
| `ort` | 2.0.0-rc.15 | ONNX Runtime bindings: run models exported from PyTorch and other frameworks | orientation |
| `linfa` | 0.9.0 | Classical ML (scikit-learn-like): clustering, linear models, SVMs | orientation |
| `ndarray` | 0.17.2 | N-dimensional arrays | orientation |

A common production pattern: train in Python, export to ONNX, serve with `ort` (or a Rust
framework's importer) behind an axum service with the usual limits and timeouts ([Production](../30-production/README.md)).
Calling hosted model APIs is ordinary HTTP client work ([Networking](../20-networking/README.md)):
timeouts, retries with backoff for rate limits, no secrets in logs.

## The mechanics: `examples/ml-basics`

What the libraries do underneath, in plain Rust and tested. Feature scaling, fitted on training
data only:

```rust,ignore
{{#include ../../examples/ml-basics/src/lib.rs:scaler}}
```

Linear regression by batch gradient descent on mean squared error:

```rust,ignore
{{#include ../../examples/ml-basics/src/lib.rs:regression}}
```

The test recovers `y = 3·x1 − 2·x2 + 5` (MSE < 1e-6) even though `x2` is in the thousands; that
only works quickly because of the scaler. k-nearest neighbours with partial selection
(`select_nth_unstable_by`) and `f64::total_cmp`, so NaN can't break the ordering:

```rust,ignore
{{#include ../../examples/ml-basics/src/lib.rs:knn}}
```

## Engineering rules

1. Validate inputs (shape, finiteness) at the boundary: NaN propagates silently through math.
2. Fit preprocessing on training data only; apply the same transform at inference.
3. Batch inference requests; bound queue length and concurrency; set timeouts.
4. Pin model files by checksum; treat model files from untrusted sources as untrusted input
   (some formats can execute code when loaded in Python; prefer `safetensors`).
5. Measure latency percentiles on target hardware; CPU SIMD features matter (`target-cpu`, see
   [Performance](../10-performance/README.md)).
