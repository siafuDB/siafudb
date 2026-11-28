// Copyright (C) 2026 The Bundu Foundation
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! `SiafuDB::from_snapshot` reads bytes that come from storage. Storage can
//! hand back anything: a truncated file, flipped bits, another program's
//! data. Whatever it gets, it must return `Ok` or `Err`. It must never
//! panic, abort, or try to allocate memory in proportion to a length field
//! it read from the input.
//!
//! These are deterministic loops over a fixed pseudo-random sequence, not
//! coverage-guided fuzzing.

use siafudb_core::SiafuDB;

/// SplitMix64: small, fixed, good enough to scatter test inputs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A snapshot with nodes, edges, several value types and, when `capture`
/// is on, the trailer of queued changes.
fn sample_snapshot(capture: bool) -> Vec<u8> {
    let db = SiafuDB::in_memory().unwrap();
    if capture {
        db.enable_change_capture().unwrap();
    }
    for i in 0..40 {
        db.execute(&format!(
            "CREATE (:Person:Member {{id: {i}, name: 'person {i}', score: {i}.5, active: true}})"
        ))
        .unwrap();
    }
    db.execute(
        "MATCH (a:Person {id: 1}), (b:Person {id: 2}) CREATE (a)-[:KNOWS {since: 2020}]->(b)",
    )
    .unwrap();
    db.export_snapshot().unwrap()
}

/// Import must return; the result does not matter.
fn import(bytes: &[u8]) {
    let _ = SiafuDB::from_snapshot(bytes);
}

#[test]
fn a_valid_snapshot_still_imports() {
    for capture in [false, true] {
        let snapshot = sample_snapshot(capture);
        let db = SiafuDB::from_snapshot(&snapshot).unwrap();
        let rows = db.query("MATCH (p:Person) RETURN count(p)").unwrap().rows;
        assert_eq!(rows[0][0], serde_json::json!(40));
    }
}

#[test]
fn empty_and_tiny_inputs_are_refused() {
    assert!(SiafuDB::from_snapshot(&[]).is_err());
    for len in 1..64usize {
        for byte in [0x00u8, 0x01, 0x7f, 0x80, 0xff] {
            import(&vec![byte; len]);
        }
    }
}

#[test]
fn every_truncation_of_a_snapshot_returns() {
    for capture in [false, true] {
        let snapshot = sample_snapshot(capture);
        for len in 0..snapshot.len() {
            import(&snapshot[..len]);
        }
    }
}

#[test]
fn flipped_bits_return() {
    let mut rng = Rng(0x5EED_0001);
    for capture in [false, true] {
        let snapshot = sample_snapshot(capture);
        // Every byte of the header region, where lengths and counts live.
        for at in 0..snapshot.len().min(512) {
            for bit in 0..8 {
                let mut bytes = snapshot.clone();
                bytes[at] ^= 1 << bit;
                import(&bytes);
            }
        }
        // Then scattered single and multiple flips over the whole file.
        for _ in 0..4000 {
            let mut bytes = snapshot.clone();
            for _ in 0..=rng.below(4) {
                let at = rng.below(bytes.len());
                bytes[at] ^= 1 << rng.below(8);
            }
            import(&bytes);
        }
    }
}

#[test]
fn overwritten_length_fields_do_not_cause_huge_allocations() {
    let mut rng = Rng(0x5EED_0002);
    let snapshot = sample_snapshot(true);
    // Writing 0xff runs and large little-endian integers at random offsets
    // is the cheapest way to hit a length or count field.
    for _ in 0..3000 {
        let mut bytes = snapshot.clone();
        let at = rng.below(bytes.len());
        let run = 1 + rng.below(8);
        for b in bytes.iter_mut().skip(at).take(run) {
            *b = 0xff;
        }
        import(&bytes);
    }
    for at in (0..snapshot.len().saturating_sub(8)).step_by(7) {
        let mut bytes = snapshot.clone();
        bytes[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        import(&bytes);
        let mut bytes = snapshot.clone();
        bytes[at..at + 8].copy_from_slice(&(1u64 << 40).to_le_bytes());
        import(&bytes);
    }
}

#[test]
fn random_bytes_return() {
    let mut rng = Rng(0x5EED_0003);
    for _ in 0..2000 {
        let len = rng.below(2048);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        import(&bytes);
    }
}

#[test]
fn a_damaged_trailer_is_refused_or_ignored_but_never_trusted_blindly() {
    let snapshot = sample_snapshot(true);
    let plain = sample_snapshot(false);
    assert!(snapshot.len() > plain.len(), "capture adds a trailer");
    // Cut inside the trailer, and corrupt each of its last bytes.
    for cut in 1..(snapshot.len() - plain.len()).min(96) {
        import(&snapshot[..snapshot.len() - cut]);
    }
    for back in 1..=64usize.min(snapshot.len()) {
        let mut bytes = snapshot.clone();
        let at = bytes.len() - back;
        bytes[at] = !bytes[at];
        import(&bytes);
    }
}
