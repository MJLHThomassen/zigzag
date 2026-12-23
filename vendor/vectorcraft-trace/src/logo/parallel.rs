//! Work shared among the computer's cores.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `f` of each of `items`, in their order: each core takes the next as it's free, this thread among
/// them. With one item, or one core, just in turn.
pub(crate) fn map<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let n = items.len();
    let cores = std::thread::available_parallelism().map_or(1, |c| c.get()).min(n);
    if cores <= 1 {
        return items.into_iter().map(f).collect();
    }
    let items: Vec<Mutex<Option<T>>> = items.into_iter().map(|t| Mutex::new(Some(t))).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(slot) = items.get(i) else { return done };
            if let Some(item) = slot.lock().ok().and_then(|mut s| s.take()) {
                done.push((i, f(item)));
            }
        }
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..cores).map(|_| s.spawn(work)).collect();
        let mut all = work();
        for other in others {
            match other.join() {
                Ok(done) => all.extend(done),
                Err(why) => std::panic::resume_unwind(why),
            }
        }
        all
    });
    all.sort_by_key(|&(i, _)| i);
    all.into_iter().map(|(_, r)| r).collect()
}

/// Rows of a plane to a piece of work: enough that starting a thread for it is worth it.
pub(crate) const BAND: usize = 64;

#[cfg(test)]
mod tests {
    #[test]
    fn the_answers_come_in_the_order_asked() {
        assert_eq!(super::map((0..500).collect(), |i: usize| i * 3), (0..500).map(|i| i * 3).collect::<Vec<_>>());
        assert!(super::map(Vec::<u8>::new(), |v| v).is_empty());
    }
}
