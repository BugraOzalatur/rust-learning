//! Execution: one reader thread, N worker threads, and the calling thread as the ordered writer.
//!
//! ```text
//!  reader ──(window token)──▶ [work queue] ──▶ worker × N ──▶ [result queue] ──▶ writer
//!    ▲                                                                             │
//!    └────────────────────── token returned when the batch is written ─────────────┘
//! ```
//!
//! A batch holds a token from the moment it is read until it is written, in input order. At most
//! `max_in_flight` batches exist anywhere in the pipeline, so memory is bounded even when one
//! slow batch makes the writer hold later ones back. When the window is full the reader blocks:
//! that is the backpressure.

use crate::plan::{Groups, Mode, Plan};
use crate::spec::Format;
use crate::value::Value;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Why a run failed. The output file is only created on success.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// Reading or writing a file failed.
    #[error("{path}: {source}")]
    Io {
        /// File.
        path: PathBuf,
        /// Cause.
        source: std::io::Error,
    },
    /// The input doesn't match the spec (e.g. missing CSV columns).
    #[error("input: {0}")]
    Input(String),
    /// More records were rejected than allowed.
    #[error("more than {limit} records rejected{}", .rejects.as_ref().map(|p| format!("; see {}", p.display())).unwrap_or_default())]
    TooManyRejects {
        /// The budget.
        limit: u64,
        /// Where the rejects were written.
        rejects: Option<PathBuf>,
    },
    /// The aggregation exceeded its memory guard.
    #[error("more than {0} distinct groups")]
    TooManyGroups(usize),
    /// Finalizing an aggregate failed (integer overflow).
    #[error("aggregate: {0}")]
    Aggregate(String),
    /// A worker panicked (a bug).
    #[error("a worker thread panicked")]
    WorkerPanic,
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> RunError + '_ {
    move |source| RunError::Io {
        path: path.to_owned(),
        source,
    }
}

/// What happened, for logs and capacity planning.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Stats {
    /// Records read (excluding the CSV header and blank NDJSON lines).
    pub records_read: u64,
    /// Records rejected (bad fields, failed derivations).
    pub records_rejected: u64,
    /// Records removed by filters.
    pub records_filtered: u64,
    /// Rows written (row mode) or groups (aggregate mode).
    pub rows_out: u64,
    /// Input bytes consumed.
    pub bytes_read: u64,
    /// Batches processed.
    pub batches: u64,
    /// Worker threads.
    pub workers: usize,
    /// Wall time.
    pub elapsed_ms: f64,
    /// Reader time spent reading and tokenizing (excludes waiting).
    pub read_ms: f64,
    /// Reader time blocked on a full window: high means downstream is the bottleneck.
    pub backpressure_ms: f64,
    /// Sum over workers of processing time.
    pub process_ms: f64,
    /// Writer time spent writing.
    pub write_ms: f64,
    /// Most batches in flight at once (≤ `max_in_flight`).
    pub peak_in_flight: usize,
}

/// One input record before parsing.
enum Raw {
    Csv(csv::ByteRecord),
    Json(Vec<u8>),
    /// Longer than `max_record_bytes`; the first bytes are kept for the rejects file.
    TooLong(usize, Vec<u8>),
}

struct Batch {
    seq: u64,
    records: Vec<(u64, Raw)>, // (1-based line, record)
}

/// A rejected record, as written to the rejects file.
#[derive(Debug, Serialize)]
struct Reject {
    line: u64,
    reason: String,
    raw: String,
}

struct Done {
    seq: u64,
    out: Vec<u8>,
    rejects: Vec<Reject>,
    rows_out: u64,
    filtered: u64,
}

/// Counting semaphore with an abort switch, plus occupancy statistics.
struct Window {
    state: Mutex<(usize, usize)>, // (in flight, peak)
    cv: Condvar,
    cap: usize,
    aborted: AtomicBool,
}

impl Window {
    fn new(cap: usize) -> Self {
        Self {
            state: Mutex::new((0, 0)),
            cv: Condvar::new(),
            cap,
            aborted: AtomicBool::new(false),
        }
    }
    /// Blocks for a token; `false` once aborted.
    fn acquire(&self) -> bool {
        // A poisoned lock only means another thread panicked; the counters stay meaningful.
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while s.0 >= self.cap && !self.aborted.load(Ordering::Acquire) {
            s = self.cv.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
        if self.aborted.load(Ordering::Acquire) {
            return false;
        }
        s.0 += 1;
        s.1 = s.1.max(s.0);
        true
    }
    fn release(&self) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.0 = s.0.saturating_sub(1);
        self.cv.notify_one();
    }
    fn abort(&self) {
        self.aborted.store(true, Ordering::Release);
        let _guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        self.cv.notify_all();
    }
    fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }
    fn peak(&self) -> usize {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).1
    }
}

/// Aborts the pipeline if a worker unwinds, so the reader and writer never wait for its batch.
struct AbortOnPanic<'a>(&'a Window);
impl Drop for AbortOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.abort();
        }
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "nanosecond totals → milliseconds for display"
)]
fn ms_of(n: &AtomicU64) -> f64 {
    n.load(Ordering::Relaxed) as f64 / 1e6
}

/// Shared counters.
#[derive(Default)]
struct Counters {
    read: AtomicU64,
    rejected: AtomicU64,
    bytes: AtomicU64,
    batches: AtomicU64,
    read_ns: AtomicU64,
    wait_ns: AtomicU64,
    process_ns: AtomicU64,
}

/// Runs the pipeline to completion.
///
/// # Errors
/// See [`RunError`]. On error the output file is not created; the rejects file (if configured)
/// is still written, since it explains the failure.
pub fn run(plan: &Plan) -> Result<Stats, RunError> {
    let started = Instant::now();
    let input = File::open(&plan.input).map_err(io(&plan.input))?;
    let out_dir = parent(&plan.output);
    let mut output = tempfile::NamedTempFile::new_in(out_dir).map_err(io(&plan.output))?;
    let mut rejects = match &plan.rejects_path {
        Some(p) => Some(BufWriter::new(
            tempfile::NamedTempFile::new_in(parent(p)).map_err(io(p))?,
        )),
        None => None,
    };

    // CSV: map schema columns to header positions before starting threads.
    let mut columns = Vec::new();
    let mut header_len = 0;
    let source = if plan.input_format == Format::Csv {
        let mut r = csv::ReaderBuilder::new()
            .delimiter(plan.delimiter)
            .has_headers(true)
            .flexible(true) // short/long rows become rejects with a clear reason, not fatal errors
            .from_reader(BufReader::with_capacity(1 << 16, input));
        let header = r
            .byte_headers()
            .map_err(|e| RunError::Input(format!("cannot read CSV header: {e}")))?
            .clone();
        header_len = header.len();
        let mut missing = Vec::new();
        for (name, _, _) in &plan.schema {
            match header.iter().position(|h| h == name.as_bytes()) {
                Some(i) => columns.push(i),
                None => missing.push(name.as_str()),
            }
        }
        if !missing.is_empty() {
            return Err(RunError::Input(format!(
                "CSV header lacks column(s): {}",
                missing.join(", ")
            )));
        }
        Source::Csv(r)
    } else {
        Source::Json(BufReader::with_capacity(1 << 16, input))
    };

    let window = Window::new(plan.execution.max_in_flight);
    let counters = Counters::default();
    let workers = plan.execution.workers;
    let (work_tx, work_rx) = sync_channel::<Batch>(plan.execution.max_in_flight);
    let work_rx = Mutex::new(work_rx);
    let (done_tx, done_rx) = sync_channel::<Done>(plan.execution.max_in_flight);
    let mut write_ns = 0u64;
    let mut rows_out = 0u64;
    let mut filtered = 0u64;
    let mut write_error: Option<RunError> = None;
    let mut read_error: Option<RunError> = None;
    let mut panicked = false;
    let mut groups = Groups::default();

    std::thread::scope(|s| {
        let reader = s.spawn(|| read_all(plan, source, &window, &counters, work_tx));
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let done_tx = done_tx.clone();
                let (work_rx, window, counters) = (&work_rx, &window, &counters);
                let cols = columns.as_slice();
                s.spawn(move || work(plan, cols, header_len, work_rx, done_tx, window, counters))
            })
            .collect();
        drop(done_tx);

        // Writer: emit batches in input order, returning each batch's token after writing it.
        if let Mode::Rows(_) = plan.mode
            && plan.output_format == Format::Csv
            && let Err(e) = write_csv_header(output.as_file_mut(), &plan.output_names)
        {
            write_error = Some(io(&plan.output)(e));
            window.abort();
        }
        let mut pending: BTreeMap<u64, Done> = BTreeMap::new();
        let mut next = 0u64;
        let mut sink = BufWriter::with_capacity(1 << 16, output.as_file_mut());
        for done in &done_rx {
            pending.insert(done.seq, done);
            while let Some(d) = pending.remove(&next) {
                next += 1;
                let t = Instant::now();
                rows_out += d.rows_out;
                filtered += d.filtered;
                if write_error.is_none() {
                    let r = sink
                        .write_all(&d.out)
                        .map_err(io(&plan.output))
                        .and_then(|()| match &mut rejects {
                            Some(w) => write_rejects(w, &d.rejects)
                                .map_err(io(plan.rejects_path.as_deref().unwrap_or(Path::new("")))),
                            None => Ok(()),
                        });
                    if let Err(e) = r {
                        write_error = Some(e);
                        window.abort(); // keep draining so workers never block on a full queue
                    }
                }
                write_ns += nanos(t.elapsed());
                window.release();
            }
        }
        if let Err(e) = sink.flush() {
            write_error.get_or_insert(io(&plan.output)(e));
        }
        drop(sink);
        match reader.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => read_error = Some(e),
            Err(_) => panicked = true,
        }
        for h in handles {
            match h.join() {
                Ok(g) => groups.merge(g),
                Err(_) => panicked = true,
            }
        }
    });

    let rejected = counters.rejected.load(Ordering::Relaxed);
    if let Some(w) = rejects.take() {
        // Published even on failure: the rejects explain it.
        let path = plan.rejects_path.as_deref().unwrap_or(Path::new(""));
        let file = w.into_inner().map_err(|e| io(path)(e.into_error()))?;
        file.persist(path).map_err(|e| io(path)(e.error))?;
    }
    if panicked {
        return Err(RunError::WorkerPanic);
    }
    if let Some(e) = read_error.or(write_error) {
        return Err(e);
    }
    if rejected > plan.max_rejects {
        return Err(RunError::TooManyRejects {
            limit: plan.max_rejects,
            rejects: plan.rejects_path.clone(),
        });
    }
    if let Mode::Aggregate { max_groups, .. } = plan.mode {
        if groups.len() > max_groups {
            return Err(RunError::TooManyGroups(max_groups));
        }
        let t = Instant::now();
        let rows = groups.finish().map_err(RunError::Aggregate)?;
        rows_out = u64::try_from(rows.len()).unwrap_or(u64::MAX);
        let mut buf = Vec::new();
        if plan.output_format == Format::Csv {
            write_csv_header(&mut buf, &plan.output_names).map_err(io(&plan.output))?;
        }
        let all: Vec<usize> = (0..plan.output_names.len()).collect();
        serialize_rows(plan, &all, rows.iter().map(Vec::as_slice), &mut buf)
            .map_err(io(&plan.output))?;
        output
            .as_file_mut()
            .write_all(&buf)
            .map_err(io(&plan.output))?;
        write_ns += nanos(t.elapsed());
    }
    // Durable, then visible: fsync the data, rename over the target, fsync the directory.
    output.as_file().sync_all().map_err(io(&plan.output))?;
    output
        .persist(&plan.output)
        .map_err(|e| io(&plan.output)(e.error))?;
    #[cfg(unix)]
    File::open(out_dir)
        .and_then(|d| d.sync_all())
        .map_err(io(out_dir))?;

    Ok(Stats {
        records_read: counters.read.load(Ordering::Relaxed),
        records_rejected: rejected,
        records_filtered: filtered,
        rows_out,
        bytes_read: counters.bytes.load(Ordering::Relaxed),
        batches: counters.batches.load(Ordering::Relaxed),
        workers,
        elapsed_ms: ms(started.elapsed()),
        read_ms: ms_of(&counters.read_ns),
        backpressure_ms: ms_of(&counters.wait_ns),
        process_ms: ms_of(&counters.process_ns),
        write_ms: ms_of(&AtomicU64::new(write_ns)), // same conversion as the shared counters
        peak_in_flight: window.peak(),
    })
}

fn parent(p: &Path) -> &Path {
    match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    }
}

enum Source {
    Csv(csv::Reader<BufReader<File>>),
    Json(BufReader<File>),
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "owning the sender closes the work queue when reading ends"
)]
fn read_all(
    plan: &Plan,
    source: Source,
    window: &Window,
    c: &Counters,
    tx: SyncSender<Batch>,
) -> Result<(), RunError> {
    let size = plan.execution.batch_rows;
    let limit = plan.execution.max_record_bytes;
    let mut seq = 0u64;
    let mut batch = Vec::with_capacity(size);
    let mut t = Instant::now();
    let mut send = |records: Vec<(u64, Raw)>, t: &mut Instant| -> bool {
        c.read_ns.fetch_add(nanos(t.elapsed()), Ordering::Relaxed);
        let w = Instant::now();
        let ok = window.acquire();
        c.wait_ns.fetch_add(nanos(w.elapsed()), Ordering::Relaxed);
        *t = Instant::now();
        if !ok {
            return false;
        }
        c.read
            .fetch_add(u64::try_from(records.len()).unwrap_or(0), Ordering::Relaxed);
        c.batches.fetch_add(1, Ordering::Relaxed);
        let sent = tx.send(Batch { seq, records }).is_ok();
        seq += 1;
        sent
    };
    match source {
        Source::Csv(mut r) => {
            let mut hint = (64, 8);
            loop {
                if window.is_aborted() {
                    return Ok(());
                }
                // Pre-size from the previous record: avoids repeated growth reallocations
                // (the profile in PERFORMANCE.md showed allocator time next to tokenizing).
                let mut rec = csv::ByteRecord::with_capacity(hint.0, hint.1);
                match r.read_byte_record(&mut rec) {
                    Ok(true) => {
                        let line = rec.position().map_or(0, csv::Position::line);
                        let len = rec.as_slice().len();
                        if len > limit {
                            let head = rec.as_slice()[..256.min(len)].to_vec();
                            batch.push((line, Raw::TooLong(len, head)));
                        } else {
                            hint = (len + 16, rec.len());
                            batch.push((line, Raw::Csv(rec)));
                        }
                        if batch.len() == size
                            && !send(
                                std::mem::replace(&mut batch, Vec::with_capacity(size)),
                                &mut t,
                            )
                        {
                            return Ok(());
                        }
                    }
                    Ok(false) => break,
                    Err(e) => {
                        window.abort();
                        return Err(RunError::Input(format!("CSV read error: {e}")));
                    }
                }
            }
            c.bytes.store(r.position().byte(), Ordering::Relaxed);
        }
        Source::Json(mut r) => {
            let mut line_no = 0u64;
            loop {
                if window.is_aborted() {
                    return Ok(());
                }
                let mut buf = Vec::new();
                let fail = |e| {
                    window.abort();
                    io(&plan.input)(e)
                };
                // Read at most limit + 1 bytes: an endless line must not exhaust memory.
                let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
                let n = (&mut r)
                    .take(cap)
                    .read_until(b'\n', &mut buf)
                    .map_err(fail)?;
                if n == 0 {
                    break;
                }
                line_no += 1;
                c.bytes
                    .fetch_add(u64::try_from(n).unwrap_or(0), Ordering::Relaxed);
                if buf.len() > limit && buf.last() != Some(&b'\n') {
                    // Skip the rest of the line in bounded chunks, keeping only its length.
                    let mut total = buf.len();
                    let mut chunk = Vec::new();
                    loop {
                        chunk.clear();
                        let m = (&mut r)
                            .take(1 << 16)
                            .read_until(b'\n', &mut chunk)
                            .map_err(fail)?;
                        total += m;
                        c.bytes
                            .fetch_add(u64::try_from(m).unwrap_or(0), Ordering::Relaxed);
                        if m == 0 || chunk.last() == Some(&b'\n') {
                            break;
                        }
                    }
                    buf.truncate(256);
                    batch.push((line_no, Raw::TooLong(total, buf)));
                    if batch.len() == size
                        && !send(
                            std::mem::replace(&mut batch, Vec::with_capacity(size)),
                            &mut t,
                        )
                    {
                        return Ok(());
                    }
                    continue;
                }
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                if buf.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                batch.push((line_no, Raw::Json(buf)));
                if batch.len() == size
                    && !send(
                        std::mem::replace(&mut batch, Vec::with_capacity(size)),
                        &mut t,
                    )
                {
                    return Ok(());
                }
            }
        }
    }
    if !batch.is_empty() {
        send(batch, &mut t);
    } else {
        c.read_ns.fetch_add(nanos(t.elapsed()), Ordering::Relaxed);
    }
    Ok(())
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "owning the sender closes the result queue when the last worker ends"
)]
fn work(
    plan: &Plan,
    columns: &[usize],
    header_len: usize,
    rx: &Mutex<Receiver<Batch>>,
    tx: SyncSender<Done>,
    window: &Window,
    c: &Counters,
) -> Groups {
    let _guard = AbortOnPanic(window);
    let mut groups = Groups::default();
    let max_groups = match plan.mode {
        Mode::Aggregate { max_groups, .. } => max_groups,
        Mode::Rows(_) => usize::MAX,
    };
    loop {
        // Hold the lock only to receive. A poisoned lock means another worker panicked; the
        // receiver itself is still usable.
        let Ok(batch) = rx.lock().unwrap_or_else(PoisonError::into_inner).recv() else {
            return groups; // reader finished
        };
        let t = Instant::now();
        let mut done = Done {
            seq: batch.seq,
            out: Vec::new(),
            rejects: Vec::new(),
            rows_out: 0,
            filtered: 0,
        };
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for (line, raw) in &batch.records {
            let parsed = match raw {
                Raw::Csv(rec) if rec.len() != header_len => {
                    Err(format!("expected {header_len} fields, found {}", rec.len()))
                }
                Raw::Csv(rec) => plan.row_from_csv(|i| rec.get(columns[i]).unwrap_or_default()),
                Raw::Json(bytes) => plan.row_from_json(bytes),
                Raw::TooLong(len, _) => Err(format!(
                    "record is {len} bytes, more than max_record_bytes ({})",
                    plan.execution.max_record_bytes
                )),
            };
            let row = parsed.and_then(|mut row| plan.derive(&mut row).map(|()| row));
            match row {
                Ok(row) if !plan.keep(&row) => done.filtered += 1,
                Ok(row) => match plan.mode {
                    Mode::Rows(_) => rows.push(row),
                    Mode::Aggregate { .. } => groups.add(plan, &row),
                },
                Err(reason) => {
                    let n = c.rejected.fetch_add(1, Ordering::Relaxed) + 1;
                    done.rejects.push(Reject {
                        line: *line,
                        reason,
                        raw: raw_text(raw),
                    });
                    if n > plan.max_rejects {
                        window.abort();
                    }
                }
            }
        }
        if let Mode::Rows(cols) = &plan.mode {
            done.rows_out = u64::try_from(rows.len()).unwrap_or(0);
            // Writing into a Vec cannot fail.
            let _ = serialize_rows(plan, cols, rows.iter().map(Vec::as_slice), &mut done.out);
        }
        if groups.len() > max_groups {
            window.abort(); // the merged count can only be larger; `run` reports the error
        }
        c.process_ns
            .fetch_add(nanos(t.elapsed()), Ordering::Relaxed);
        if tx.send(done).is_err() {
            return groups;
        }
    }
}

/// The raw record for the rejects file, truncated to 1 KiB.
fn raw_text(raw: &Raw) -> String {
    let s = match raw {
        Raw::Csv(rec) => rec
            .iter()
            .map(String::from_utf8_lossy)
            .collect::<Vec<_>>()
            .join(","),
        Raw::Json(b) | Raw::TooLong(_, b) => String::from_utf8_lossy(b).into_owned(),
    };
    let mut end = s.len().min(1024);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn write_rejects(w: &mut impl Write, rejects: &[Reject]) -> std::io::Result<()> {
    for r in rejects {
        serde_json::to_writer(&mut *w, r)?;
        w.write_all(b"\n")?;
    }
    Ok(())
}

fn write_csv_header(w: &mut impl Write, names: &[String]) -> std::io::Result<()> {
    let mut csv = csv::Writer::from_writer(w);
    csv.write_record(names)?;
    csv.flush()
}

/// Serializes rows (projected to `cols`) in the plan's output format.
fn serialize_rows<'r>(
    plan: &Plan,
    cols: &[usize],
    rows: impl Iterator<Item = &'r [Value]>,
    out: &mut Vec<u8>,
) -> std::io::Result<()> {
    match plan.output_format {
        Format::Csv => {
            let mut w = csv::WriterBuilder::new()
                .has_headers(false)
                .from_writer(out);
            let mut field = String::new();
            for row in rows {
                for &i in cols {
                    field.clear();
                    row[i].write_csv(&mut field);
                    w.write_field(&field)?;
                }
                w.write_record(std::iter::empty::<&[u8]>())?;
            }
            w.flush()
        }
        Format::Ndjson => {
            // Serializing a string cannot fail; keys are escaped once per batch, not per row.
            let keys: Vec<String> = cols
                .iter()
                .zip(&plan.output_names)
                .map(|(_, n)| serde_json::to_string(n).unwrap_or_default())
                .collect();
            for row in rows {
                out.push(b'{');
                for (k, (&i, key)) in cols.iter().zip(&keys).enumerate() {
                    if k > 0 {
                        out.push(b',');
                    }
                    out.extend_from_slice(key.as_bytes());
                    out.push(b':');
                    serde_json::to_writer(&mut *out, &row[i].to_json())?;
                }
                out.extend_from_slice(b"}\n");
            }
            Ok(())
        }
    }
}
