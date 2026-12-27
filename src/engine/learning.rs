use super::{Buffer, Detector};
use std::{
    collections::{HashMap, hash_map::RandomState},
    hash::BuildHasher,
};
use zeroize::Zeroizing;

// No text history. Count only explicit overrides, using a process-local key.
// Saturated counters suppress repeated prompts until reset or restart.
#[derive(Default)]
pub struct Learning {
    salt: RandomState,
    counts: HashMap<u64, u8>,
}

impl Learning {
    pub fn offer_key(&self, word: &str, switch: bool) -> u64 {
        self.salt.hash_one((word, switch))
    }

    // Retry only on the next explicit correction. Do not retain the word.
    pub fn undelivered(&mut self, key: u64) {
        if let Some(count) = self.counts.get_mut(&key) {
            *count = count.saturating_sub(1);
        }
    }

    pub fn observe(
        &mut self,
        buffer: &Buffer,
        detector: &Detector,
    ) -> Option<(Zeroizing<String>, bool)> {
        let s = detector.settings();
        if !s.learning {
            return None;
        }
        let (word, sw) = buffer.feedback(detector)?;
        let key = self.offer_key(&word, sw);
        if self.counts.len() >= 256 && !self.counts.contains_key(&key) {
            self.counts.clear();
        }
        let count = self.counts.entry(key).or_default();
        if *count >= s.repetitions {
            return None;
        }
        *count += 1;
        (*count == s.repetitions).then_some((word, sw))
    }
}
