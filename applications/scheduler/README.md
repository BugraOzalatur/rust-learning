# scheduler (advanced): async job scheduler

Library on Tokio, with a demo (`cargo run -p scheduler --example demo`).

```rust,ignore
let s = Scheduler::start(unix_now_secs, /* max concurrent jobs */ 8);
let id = s.add(JobSpec::new("report", Schedule::Cron(Cron::parse("0 9 * * 1-5")?)), || async {
    send_report().await.map_err(Into::into)
})?;
s.stats(id);                                   // started / succeeded / failed / skipped / coalesced / last_error
s.shutdown(Duration::from_secs(30)).await;     // stop scheduling, drain, abort leftovers
```

## Algorithms

| Part | Implementation | Cost |
|---|---|---|
| Timer queue | `BinaryHeap<Reverse<(due, generation, id)>>` + one driver task sleeping until the earliest due time; `add` wakes it via `Notify` | add O(log n), fire O(log n) |
| Removal | Lazy: drop the job from the table; its heap entry is skipped when popped | O(1) |
| Cron | Bitset per field; `next_after` scans forward day by day (≤ 5 years), then minute bits on the matching day | ≤ ~1 830 day checks + 1 440 bit tests |
| Calendar | Hinnant's `civil_from_days`, UTC only; weekday = (days + 4) mod 7 | O(1) |

A hierarchical timer wheel (Tokio uses one internally) gives O(1) insert for huge numbers of
short timers. A heap is simpler and fine for thousands of jobs.

## Semantics

- **Every(d):** the first run is `d` after `add`; the next is `d` after the actual fire time (fixed delay, not fixed rate).
- **Missed runs are coalesced:** after a late wake-up the job runs once; `coalesced` counts the missed due times. No catch-up storm after a laptop sleeps.
- **Overlap:** `Skip` (default) or `Parallel(n)` per job; skipped runs are counted. Plus a global semaphore across all jobs.
- **Isolation:** each run is its own task: a panic becomes `failed` with `"job panicked"`; a timeout aborts the run.
- **Cron + clocks:** wall time = wall-at-start + monotonic elapsed. Tests can drive cron on the paused clock, but **wall-clock steps after start (NTP, manual changes) aren't followed**. UTC only: no time zones, no DST.
- **Shutdown:** stop scheduling → wait `grace` → abort what's left (the job task itself, not just its wrapper).

## Failure modes

| Situation | Behaviour |
|---|---|
| Job returns `Err` / panics / exceeds `timeout` | `failed += 1`, `last_error` set; schedule continues |
| Job slower than its interval | `Skip`: runs skipped; `Parallel(n)`: up to n concurrent |
| All global permits busy | Runs wait for a permit; they're already counted as started |
| `0 0 30 2 *` or `Every(0)` | Rejected at `add` (`NeverFires`, `Zero`) |
| Process crash | **Nothing is persisted**: schedules live in memory. Durable scheduling needs storage plus at-least-once semantics (see `job-processor` and Production B) |
| Many one-shot jobs over time | Stats of finished jobs are kept (a few hundred bytes each) so outcomes stay observable; a long-running service should prune them |

## Bugs found by tests

- `shutdown` aborted the wrapper task, but the job ran in an inner `tokio::spawn`, and dropping a
  `JoinHandle` *detaches* the task. Aborted jobs kept running after shutdown returned. Fixed
  with an abort-on-drop guard; `shutdown_waits_then_aborts` is the regression test.
- One-shot jobs lost their stats when they completed; stats now outlive the job.

## Testing

All scheduling tests run on Tokio's paused clock, with exact virtual times and no real waiting:
- interval and one-shot runs;
- cron at midnight fires at exactly +30 s and +30 s + 1 day of virtual time;
- `Skip` and `Parallel(2)` overlap counts;
- error, timeout and panic recording;
- the global cap (peak = 2 of 6 jobs);
- shutdown waits, then aborts.

Cron unit tests use reference timestamps computed with Python's `datetime`: weekdays, leap day,
31st skipping short months, the dom/dow OR rule, and "never". A property test compares
`next_after` with a brute-force minute scan.
