# Performance

## Environment and method

Apple M5 (10 cores), macOS 26, rustc 1.100.1, release profile, files on the internal SSD
(warm page cache after the first run). Data from `dproc gen --bad-every 10007`. Timing from the
engine's statistics; peak RSS from `/usr/bin/time -l`. Each configuration was run twice; both runs are listed.

Inputs: `sales.csv` 2 M rows / 77 MiB, `sales.ndjson` 2 M rows / 176 MiB, `big.csv` 8 M rows / 311 MiB.

## Scaling with workers

**CSV → derive → filter → aggregate by region** (`examples/revenue_by_region.json`):

| Workers | Run 1 | Run 2 | Reader busy | Reader blocked (backpressure) | Peak RSS |
|---|---|---|---|---|---|
| 1 | 407 ms (4.9 M rec/s) | 410 ms | 128 ms | 258 ms | 20.6 MiB |
| 2 | 201 ms (9.9 M rec/s) | 200 ms | 120 ms | 66 ms | 20.6 MiB |
| 4 | 134 ms (14.9 M rec/s) | 137 ms | 122 ms | 0 ms | 14–16 MiB |
| 8 | 128 ms (15.6 M rec/s) | 135 ms | 119 ms | 0 ms | 11–12 MiB |

**NDJSON → derive → filter → project → NDJSON** (`examples/large_orders.json`):

| Workers | Run 1 | Run 2 | Reader busy | Reader blocked | Peak RSS |
|---|---|---|---|---|---|
| 1 | 856 ms (2.3 M rec/s) | 883 ms | 72 ms | 747 ms | 12–13 MiB |
| 2 | 454 ms (4.4 M rec/s) | 439 ms | 63 ms | 368 ms | 13 MiB |
| 4 | 239 ms (8.4 M rec/s) | 248 ms | 110 ms | 113 ms | 15 MiB |
| 8 | 179 ms (11.2 M rec/s) | 174 ms | 106 ms | 59 ms | 15 MiB |

How to read the statistics:
- With few workers, the reader is mostly *blocked*: the workers are the bottleneck, and the window
  turns that into backpressure instead of memory growth.
- With CSV and 4+ workers, the reader is never blocked and is busy for nearly the whole run: the
  single CSV tokenizer is now the bottleneck, which is why 8 workers barely beat 4 (3.2× total).
- NDJSON keeps scaling (4.9× at 8 workers), because JSON parsing runs in the workers and the
  reader only splits lines. `process_ms` grows with workers (825 → 1 260 ms of summed CPU time),
  which suggests contention: memory bandwidth, allocator, the shared receive lock.

## Memory

8 M-row CSV (311 MiB, 4× the 2 M-row file): peak RSS 20.6 MiB with 1 worker, 12.8 MiB with 8, the
same range as for the 77 MiB file. Memory follows the window and batch size, not the input size.
(With 1 worker the window is constantly full, so RSS is highest.)

## Profile and the optimization it led to

`/usr/bin/sample <pid> 1` on the 8 M-row CSV run with 1 worker. Top of stack, excluding idle
waits, *before* the change:

| Samples | Function |
|---|---|
| 222 | `csv_core::Reader::read_record` (tokenizing) |
| 209 + 76 + 66 + 53 + 47 | `free`, `realloc`, `malloc` and related allocator calls |
| 92 | `core::str::from_utf8` (field validation in workers) |
| 71 | `dataproc::value::from_csv` |

Each record started as an empty `ByteRecord` and grew by reallocation. Pre-sizing it from the
previous record (`ByteRecord::with_capacity`) changed the 8 M-row run (4 workers) from 1 482–1 488 ms
to 502–560 ms (three runs), and the reader stopped being the bottleneck below 4 workers. After the
change, the profile is led by `free`, `csv_core::read_record`, `from_utf8` and `str::trim`
(per-field parsing in the workers).

Possible next steps (not done; measure first): reuse per-worker row buffers; parse numbers from
bytes without UTF-8 validation; parallel CSV tokenizing for very large files.

## Sizing guidance

- `workers`: about the core count for NDJSON. For CSV, beyond ~4 the tokenizer limits.
- `batch_rows` × `max_in_flight` × average record size ≈ data in flight. Defaults (4096 × 16)
  kept RSS ≤ 24 MiB here.
- Expect different absolute numbers on other hardware and with cold caches or network storage;
  rerun `bench`-style measurements on the target machine.
