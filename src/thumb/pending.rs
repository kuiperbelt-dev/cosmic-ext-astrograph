//! The card actions that are running on worker threads.
//!
//! A card runs one job of each kind at a time, so a second press of the same button does nothing, while a slow text
//! read does not hold up Copy or Delete on the same card. Each job has a flag that cancels it.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Pending<K> {
    running: HashMap<(String, u32, K), Arc<AtomicBool>>,
}

impl<K: Hash + Eq + Copy> Pending<K> {
    pub fn new() -> Pending<K> {
        Pending {
            running: HashMap::new(),
        }
    }

    /// Registers a job of `kind` on a card. `None` when one of that kind is already running there.
    pub fn start(&mut self, screen: &str, card: u32, kind: K) -> Option<Arc<AtomicBool>> {
        let key = (screen.to_owned(), card, kind);
        if self.running.contains_key(&key) {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.running.insert(key, cancel.clone());
        Some(cancel)
    }

    pub fn finish(&mut self, screen: &str, card: u32, kind: K) {
        self.running.remove(&(screen.to_owned(), card, kind));
    }

    /// Asks every job on a card to stop.
    pub fn cancel_card(&self, screen: &str, card: u32) {
        for ((s, c, _), flag) in &self.running {
            if s == screen && *c == card {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }
}
