//! The same work on many files, on several threads. The window keeps threads for itself.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn threads(items: usize) -> usize {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    cores.saturating_sub(2).clamp(1, 12).min(items.max(1))
}

/// `f` on every item; the results keep the order of the items. The first error, in that order, is
/// returned and stops the work left. `done` is told on the calling thread how many items are over.
pub fn map<T: Sync, R: Send, E: Send>(items: &[T], f: impl Fn(&T) -> Result<R, E> + Sync, mut done: impl FnMut(usize)) -> Result<Vec<R>, E> {
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let mut results: Vec<Option<Result<R, E>>> = items.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        for _ in 0..threads(items.len()) {
            let (send, next, stop, f) = (send.clone(), &next, &stop, &f);
            scope.spawn(move || while !stop.load(Ordering::Relaxed) {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(i) else { break };
                let r = f(item);
                if r.is_err() { stop.store(true, Ordering::Relaxed); }
                if send.send((i, r)).is_err() { break; }
            });
        }
        drop(send);
        for (n, (i, r)) in receive.into_iter().enumerate() { results[i] = Some(r); done(n + 1); }
    });
    // Items are taken in order: the ones never started all come after an error.
    results.into_iter().flatten().collect()
}

/// `map` for work that returns nothing and shows no progress.
pub fn each<T: Sync, E: Send>(items: &[T], f: impl Fn(&T) -> Result<(), E> + Sync) -> Result<(), E> { map(items, f, |_| {}).map(|_| ()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_order_and_first_error() {
        let items: Vec<usize> = (0..500).collect();
        let mut seen = 0;
        assert_eq!(map(&items, |i| Ok::<_, String>(i * 2), |n| seen = n), Ok(items.iter().map(|i| i * 2).collect::<Vec<_>>()));
        assert_eq!(seen, 500);
        let r = map(&items, |i| if *i >= 40 { Err(*i) } else { Ok(*i) }, |_| {});
        assert_eq!(r, Err(40));
        assert_eq!(map(&[] as &[usize], |i| Ok::<_, String>(*i), |_| {}), Ok(vec![]));
    }
}
