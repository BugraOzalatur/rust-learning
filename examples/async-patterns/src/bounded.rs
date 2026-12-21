//! Bounded concurrency: never spawn an unbounded number of tasks.

use std::future::Future;
use tokio::task::JoinSet;

// ANCHOR: bounded
/// Runs `job(item)` for every item with at most `limit` jobs in flight, and
/// returns the results **in input order**.
///
/// Why bounded: spawning one task per item (`for x in items { tokio::spawn(..) }`)
/// makes memory, open sockets and downstream load proportional to the input
/// size. A limit turns that into constant resource use plus backpressure.
///
/// A panicking job is turned into `Err(JobFailed::Panicked)` instead of
/// tearing down the caller. Dropping the returned future aborts every
/// in-flight job, because `JoinSet` aborts its tasks on drop.
pub async fn run_bounded<T, R, E, F, Fut>(
    items: Vec<T>,
    limit: usize,
    job: F,
) -> Vec<Result<R, JobFailed<E>>>
where
    T: Send + 'static,
    R: Send + 'static,
    E: Send + 'static,
    F: Fn(T) -> Fut,
    Fut: Future<Output = Result<R, E>> + Send + 'static,
{
    let limit = limit.max(1);
    let total = items.len();
    let mut results: Vec<Option<Result<R, JobFailed<E>>>> = (0..total).map(|_| None).collect();
    let mut set = JoinSet::new();
    let mut ids = std::collections::HashMap::new(); // task id → input index, to place panics correctly
    let mut pending = items.into_iter().enumerate();

    loop {
        // Top up to `limit` in-flight tasks.
        while set.len() < limit {
            let Some((idx, item)) = pending.next() else {
                break;
            };
            let fut = job(item);
            let handle = set.spawn(async move { (idx, fut.await) });
            ids.insert(handle.id(), idx);
        }
        // Wait for any task to finish; `None` means everything is done.
        let Some(joined) = set.join_next_with_id().await else {
            break;
        };
        match joined {
            Ok((id, (idx, outcome))) => {
                ids.remove(&id);
                results[idx] = Some(outcome.map_err(JobFailed::Job));
            }
            Err(join_err) => {
                if let Some(idx) = ids.remove(&join_err.id()) {
                    results[idx] = Some(Err(JobFailed::Panicked));
                }
            }
        }
    }
    results
        .into_iter()
        .map(|r| r.unwrap_or(Err(JobFailed::Panicked)))
        .collect()
}

/// Why a job produced no value.
#[derive(Debug, PartialEq, Eq)]
pub enum JobFailed<E> {
    /// The job returned an error.
    Job(E),
    /// The job panicked (or was cancelled).
    Panicked,
}
// ANCHOR_END: bounded

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn respects_limit_and_preserves_order() {
        let in_flight = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let (f, p) = (Arc::clone(&in_flight), Arc::clone(&peak));
        let results = run_bounded((0..20u64).collect(), 3, move |n| {
            let (f, p) = (Arc::clone(&f), Arc::clone(&p));
            async move {
                let now = f.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(now, Ordering::SeqCst);
                // Varying durations so tasks complete out of order.
                tokio::time::sleep(Duration::from_millis(100 - n * 3)).await;
                f.fetch_sub(1, Ordering::SeqCst);
                if n == 7 { Err("seven") } else { Ok(n * 10) }
            }
        })
        .await;
        assert_eq!(
            peak.load(Ordering::SeqCst),
            3,
            "never more than `limit` in flight"
        );
        assert_eq!(results.len(), 20);
        assert_eq!(results[0], Ok(0));
        assert_eq!(results[19], Ok(190));
        assert_eq!(results[7], Err(JobFailed::Job("seven")));
    }

    #[tokio::test]
    async fn panics_are_isolated() {
        let results = run_bounded(vec![1, 2, 3], 2, |n: i32| async move {
            assert!(n != 2, "boom");
            Ok::<_, ()>(n)
        })
        .await;
        assert_eq!(results, [Ok(1), Err(JobFailed::Panicked), Ok(3)]);
    }

    #[tokio::test]
    async fn empty_input() {
        let r = run_bounded(Vec::<u8>::new(), 4, |n| async move { Ok::<_, ()>(n) }).await;
        assert!(r.is_empty());
    }
}
