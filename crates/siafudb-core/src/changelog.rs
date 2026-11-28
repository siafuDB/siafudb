// Copyright (C) 2026 The Bundu Foundation
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// siafudb-core/src/changelog.rs
//
// Engine-level change log.
//
// Every successful `SiafuDB::execute()` appends one entry while mutation
// tracking is on. The entries are intentionally lean — query text plus
// what the engine reports affected — so the sync protocol layer can
// translate them into richer Mutation / MutationBatch structures.
//
// The log is the bridge between the engine (which knows what was written)
// and the sync layer (which knows where it needs to go). It does not
// itself decide identity, transformation, or transport.
//
// The log lives in memory and is bounded: it keeps the most recent
// `capacity` entries and drops the oldest beyond that, so a long-lived
// database does not grow without limit and does not hold old query
// parameters (which are user data) forever. Sequence numbers keep
// counting, so a reader can tell that entries were dropped.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
// web-time: std::time::SystemTime panics on wasm32-unknown-unknown.
use web_time::{SystemTime, UNIX_EPOCH};

/// One captured engine-level change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeLogEntry {
    /// Monotonic sequence number; starts at 1 within a database.
    pub sequence: u64,
    /// Unix timestamp in milliseconds when the change was captured.
    pub timestamp_ms: u64,
    /// The raw query string executed.
    pub query: String,
    /// How many graph elements the engine reported affected.
    pub rows_affected: usize,
    /// Bound parameters (`$name`) the query was executed with. Replay must
    /// bind the same values; never interpolate them into `query`.
    #[serde(default)]
    pub params: serde_json::Map<String, serde_json::Value>,
}

/// How many entries a [`ChangeLog`] keeps unless told otherwise.
pub const DEFAULT_CHANGE_LOG_CAPACITY: usize = 10_000;

/// Log of the most recent engine-level changes.
///
/// Bounded: once it holds [`capacity`](ChangeLog::capacity) entries, each
/// new entry drops the oldest. Sequence numbers are never reused, so a
/// reader that asks for entries after `n` and gets a first entry later than
/// `n + 1` knows the ones in between were dropped (see
/// [`first_sequence`](ChangeLog::first_sequence) and
/// [`dropped`](ChangeLog::dropped)).
#[derive(Debug)]
pub struct ChangeLog {
    entries: VecDeque<ChangeLogEntry>,
    next_sequence: u64,
    capacity: usize,
    dropped: u64,
}

impl Default for ChangeLog {
    fn default() -> Self {
        Self::new()
    }
}

impl ChangeLog {
    /// A log that keeps [`DEFAULT_CHANGE_LOG_CAPACITY`] entries.
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_CHANGE_LOG_CAPACITY)
    }

    /// A log that keeps at most `capacity` entries. `0` keeps none: entries
    /// are still numbered, and counted as dropped.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            next_sequence: 1,
            capacity,
            dropped: 0,
        }
    }

    /// The most entries this log keeps.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Change how many entries are kept. Shrinking drops the oldest now.
    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity;
        self.trim();
    }

    /// How many entries have been dropped to stay within the capacity.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Sequence number of the oldest entry still held, if any.
    pub fn first_sequence(&self) -> Option<u64> {
        self.entries.front().map(|e| e.sequence)
    }

    fn trim(&mut self) {
        while self.entries.len() > self.capacity {
            self.entries.pop_front();
            self.dropped += 1;
        }
    }

    /// Append a new entry and return its sequence number.
    pub fn append(
        &mut self,
        query: String,
        rows_affected: usize,
        params: serde_json::Map<String, serde_json::Value>,
    ) -> u64 {
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let sequence = self.next_sequence;
        self.entries.push_back(ChangeLogEntry {
            sequence,
            timestamp_ms,
            query,
            rows_affected,
            params,
        });
        self.next_sequence += 1;
        self.trim();
        sequence
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Clone of every entry currently held, oldest first.
    pub fn snapshot(&self) -> Vec<ChangeLogEntry> {
        self.entries.iter().cloned().collect()
    }

    /// Clone of every held entry with `sequence > since`, oldest first.
    pub fn since(&self, since: u64) -> Vec<ChangeLogEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.sequence > since)
            .cloned()
            .collect()
    }
}

/// Thread-safe handle to a [`ChangeLog`] — what the engine and sync layer share.
pub type SharedChangeLog = Arc<Mutex<ChangeLog>>;
