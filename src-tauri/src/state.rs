//! Shared helpers for the app's `Mutex`-guarded state.

use std::sync::{Mutex, MutexGuard};

/// Locks `mutex`, recovering rather than propagating if a previous holder panicked.
///
/// Every value guarded this way is replaced wholesale (`*guard = ..`, `.take()`)
/// or mutated field-by-field with independent fields, so a poisoned lock never
/// exposes a half-written value — it only tells us some other thread died.
/// Recovering here matters for two reasons:
///
/// 1. `Drop` guards run during unwind. A panicking `.lock().unwrap()` inside a
///    `Drop` impl aborts the process instead of unwinding, so cleanup paths must
///    never be able to panic on a poisoned lock.
/// 2. Propagating poisoning permanently bricks the feature. Before this existed,
///    one panicked workflow thread made every later `run_workflow` fail with
///    "Workflow state unavailable" until the app restarted.
pub fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn recovers_after_a_holder_panics() {
        let mutex = Arc::new(Mutex::new(41));
        let poisoner = Arc::clone(&mutex);
        // Panic while holding the lock, poisoning it.
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.lock().unwrap();
            panic!("intentional");
        })
        .join();

        assert!(mutex.lock().is_err(), "expected the lock to be poisoned");
        *lock_or_recover(&mutex) += 1;
        assert_eq!(*lock_or_recover(&mutex), 42);
    }
}
