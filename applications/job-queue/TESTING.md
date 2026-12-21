# Testing

```bash
cargo test                                    # 9 unit + 13 integration (Docker: PostgreSQL 17 per test)
SKIP_DOCKER_TESTS=1 cargo test                # explicit opt-out
cargo run --release --example throughput      # PERFORMANCE.md
```

Integration tests use real PostgreSQL, real workers and the real API on a socket. Timing is real
time, not Tokio's paused clock, because leases, backoff and `run_at` are computed by PostgreSQL's
`now()`. Intervals are short (lease 1 s, reap 200 ms), and every wait is a bounded poll on
observable state. Unit tests that don't involve the database use the paused clock.

| Test | Proves |
|---|---|
| `api_submit_process_inspect_and_validate` | Submit → run → result; `Location`; stats and metrics; 422 lists every field; unknown fields 400; 413; JSON errors; keyset pagination (3 pages, no gaps) |
| `idempotency_keys_deduplicate_submissions` | Replay 200, same id; different request 409; per-queue scope; 16 concurrent duplicates → exactly 1 insert |
| `api_token_is_enforced_when_configured` | 401 with `WWW-Authenticate`; probes open |
| `retries_back_off_then_dead_letter_and_can_be_retried` | flaky succeeds on attempt 3; exhausted retries → dead with message; permanent → dead after 1; unknown kind → dead; manual retry resets attempts; counters |
| `cancellation_of_queued_running_and_finished_jobs` | Queued → cancelled at once; running → cancelled within 2 s (next heartbeat); finished → conflict |
| `crashed_worker_jobs_are_recovered_and_its_late_writes_fenced` | A claimer that never heartbeats: jobs requeued (attempt 2) or dead-lettered (`max_attempts` 1); its late writes are fenced |
| `lease_tokens_fence_claims_of_the_same_worker` | **Regression:** a stale attempt can't renew or write over a later claim by the same worker |
| `heartbeats_keep_long_jobs_leased` | A 3.5-lease job with a competing reaper is never reaped |
| `bounded_concurrency_and_no_duplicates_without_crashes` | 120 jobs, 3 workers × 4: each ran exactly once; per-worker max ≤ 4; global max between 5 and 12 |
| `graceful_shutdown_finishes_short_jobs_and_releases_long_ones` | Short job finishes in grace; cooperative and non-cooperative long jobs released with attempts 0; stop < 3 s |
| `timeouts_and_panics_are_retryable_failures` | Timeouts and panics are retried, then dead-lettered with clear messages |
| `priority_order_and_scheduled_start` | Strict priority with one slot; a scheduled job doesn't start before `run_at` |
| `openapi_documents_exactly_the_routes` | Spec and router agree |

Unit tests: backoff caps and bounds; status parsing; validation mirrors the CHECK constraints;
error clipping on UTF-8 boundaries; histogram cumulativity and exposition format; demo handler
contracts (SHA-256 "abc" FIPS 180-2 vector; cooperative cancellation under the paused clock); cursor parsing.

## Bugs found during development

1. **Fencing by worker id (fixed).** Writes and heartbeats were scoped to the worker id. A stale
   attempt could overwrite a later claim of the same job by the same worker, and an orphaned claim
   would be renewed forever. Fixed with a per-claim `lease_id`, with a regression test.
2. **Unexplained timeout (not reproduced since).** Before that fix, 1 run in 5 timed out in the
   120-job test. It hasn't recurred in 16 consecutive full-suite runs after the fix. The cause was
   not proven; the most likely candidate is fix 1, since an orphaned claim would never complete.
   The test now prints the queue state and worker metrics if it ever times out again.

## Fault injection in Docker (2026-12-13)

| Experiment | Result |
|---|---|
| `docker compose up` (db, api, 2 workers × 8, lease 10 s), 200 × 1.5 s jobs, `docker kill -s KILL` one worker mid-run | Its 8 in-flight jobs reaped by the other worker; all 200 succeeded 30 s after the kill; 192 with attempts 1, 8 with attempts 2 |
| Same `Idempotency-Key` resubmitted | 200 (replay) |
| `docker compose stop worker` with 6 × 4 s and 2 × 60 s jobs in flight, grace 15 s | 6 succeeded, 2 released (attempts 0); exit 0 after 16 s |
| Worker self-probe `jobs healthcheck` (port 9090) | OK |
| API logs grepped for the database password | 0 lines |

## Verification record

| Check | Result |
|---|---|
| `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings` | OK |
| `cargo test` | 9 unit + 13 integration passed; integration suite passed 16 consecutive runs after the fencing fix |
| `cargo doc`, `cargo +1.89 check`, `cargo deny check` | see the handbook VERIFICATION.md |

## Not covered

Database failover during load, network partitions (only simulated via a non-heartbeating claimer),
long soak tests, fuzzing of payloads.
