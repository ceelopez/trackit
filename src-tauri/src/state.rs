//! Shared helpers for the app's `Mutex`-guarded state.

use std::sync::{Mutex, MutexGuard};

/// Locks `mutex`, recovering rather than propagating if a previous holder panicked.
///
/// Values guarded this way are replaced wholesale or mutated field-by-field, so
/// recovering from poisoning is safer than permanently disabling timers after a
/// worker thread exits unexpectedly.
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
