//! Brute-force protection for sign-in: per IP and per username, 10 failures in 15 minutes lock that
//! key for the rest of the window. An attempt counts before its password is checked, so guesses sent all
//! at once can't slip past the limit while the first ones are still being hashed.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(15 * 60);
const MAX_FAILS: u32 = 10;
/// A flood of made-up usernames must not grow the map without bound.
const MAX_KEYS: usize = 20_000;

#[derive(Default)]
pub struct Limits(Mutex<HashMap<String, (u32, Instant)>>);

impl Limits {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, (u32, Instant)>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Minutes left while the key is locked, else 0.
    pub fn blocked(&self, key: &str) -> u64 {
        Self::wait(&mut self.lock(), key)
    }

    /// Start an attempt: Err with the minutes to wait when any key is locked, else every key has one more
    /// failure, until `forgive` or `clear` takes it back.
    pub fn attempt(&self, keys: &[&str]) -> Result<(), u64> {
        let mut m = self.lock();
        let wait = keys.iter().map(|k| Self::wait(&mut m, k)).max().unwrap_or(0);
        if wait > 0 {
            return Err(wait);
        }
        for k in keys {
            Self::count(&mut m, k);
        }
        Ok(())
    }

    /// The attempt succeeded: it was no failure.
    pub fn forgive(&self, key: &str) {
        let mut m = self.lock();
        if let Some(e) = m.get_mut(key) {
            e.0 = e.0.saturating_sub(1);
            if e.0 == 0 {
                m.remove(key);
            }
        }
    }

    fn wait(m: &mut HashMap<String, (u32, Instant)>, key: &str) -> u64 {
        let Some(&(count, first)) = m.get(key) else { return 0 };
        let age = first.elapsed();
        if age > WINDOW {
            m.remove(key);
            return 0;
        }
        if count >= MAX_FAILS { (WINDOW - age).as_secs().div_ceil(60) } else { 0 }
    }

    fn count(m: &mut HashMap<String, (u32, Instant)>, key: &str) {
        match m.get_mut(key) {
            Some(e) if e.1.elapsed() <= WINDOW => e.0 += 1,
            _ => {
                if m.len() >= MAX_KEYS {
                    m.retain(|_, (_, first)| first.elapsed() <= WINDOW);
                    if m.len() >= MAX_KEYS {
                        // still full: drop the oldest
                        if let Some(oldest) = m.iter().min_by_key(|(_, (_, f))| *f).map(|(k, _)| k.clone()) {
                            m.remove(&oldest);
                        }
                    }
                }
                m.insert(key.to_owned(), (1, Instant::now()));
            }
        }
    }

    pub fn clear(&self, key: &str) {
        self.lock().remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_after_ten() {
        let l = Limits::default();
        for _ in 0..9 {
            assert_eq!(l.attempt(&["ip:x"]), Ok(()));
        }
        assert_eq!(l.blocked("ip:x"), 0);
        assert_eq!(l.attempt(&["ip:x"]), Ok(()));
        assert_eq!(l.blocked("ip:x"), 15);
        assert_eq!(l.attempt(&["ip:y", "ip:x"]), Err(15));
        l.clear("ip:x");
        assert_eq!(l.blocked("ip:x"), 0);
    }

    #[test]
    fn a_success_takes_its_attempt_back() {
        let l = Limits::default();
        for _ in 0..50 {
            assert_eq!(l.attempt(&["ip:x"]), Ok(()));
            l.forgive("ip:x");
        }
        assert!(l.lock().is_empty());
    }
}
