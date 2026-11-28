// Copyright (C) 2026 The Bundu Foundation
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0

//! Milestone 2 smoke test — change log captures mutations automatically.

use siafudb_core::SiafuDB;

#[test]
fn writes_append_entries_in_order() {
    let db = SiafuDB::in_memory().unwrap();

    db.execute("CREATE (:Person {name: 'Amara'})").unwrap();
    db.execute("CREATE (:Person {name: 'Tatenda'})").unwrap();
    db.execute("CREATE (:Person {name: 'Kofi'})").unwrap();

    let log = db.change_log();
    let snapshot = log.lock().unwrap().snapshot();

    assert_eq!(snapshot.len(), 3);
    assert_eq!(snapshot[0].sequence, 1);
    assert_eq!(snapshot[1].sequence, 2);
    assert_eq!(snapshot[2].sequence, 3);
    assert!(snapshot[0].query.contains("Amara"));
    assert!(snapshot[1].query.contains("Tatenda"));
    assert!(snapshot[2].query.contains("Kofi"));
}

#[test]
fn reads_do_not_append() {
    let db = SiafuDB::in_memory().unwrap();
    db.execute("CREATE (:Person {name: 'Amara'})").unwrap();

    db.query("MATCH (p:Person) RETURN p.name").unwrap();
    db.query("MATCH (p:Person) RETURN p.name").unwrap();

    let log = db.change_log();
    assert_eq!(
        log.lock().unwrap().len(),
        1,
        "only the CREATE should be logged"
    );
}

#[test]
fn disabling_mutation_tracking_skips_capture() {
    let db = SiafuDB::in_memory().unwrap();
    db.execute("CREATE (:Person {name: 'Amara'})").unwrap();

    db.set_mutation_tracking(false);
    db.execute("CREATE (:Person {name: 'Tatenda'})").unwrap();
    db.execute("CREATE (:Person {name: 'Kofi'})").unwrap();

    let log = db.change_log();
    let snapshot = log.lock().unwrap().snapshot();
    assert_eq!(snapshot.len(), 1, "only the first write was tracked");
    assert!(snapshot[0].query.contains("Amara"));
}

#[test]
fn since_returns_only_newer_entries() {
    let db = SiafuDB::in_memory().unwrap();
    db.execute("CREATE (:Person {name: 'Amara'})").unwrap();
    db.execute("CREATE (:Person {name: 'Tatenda'})").unwrap();
    db.execute("CREATE (:Person {name: 'Kofi'})").unwrap();

    let log = db.change_log();
    let after_first = log.lock().unwrap().since(1);

    assert_eq!(after_first.len(), 2);
    assert_eq!(after_first[0].sequence, 2);
    assert_eq!(after_first[1].sequence, 3);
}

#[test]
fn the_log_is_bounded_and_drops_the_oldest_entries() {
    let db = SiafuDB::in_memory().unwrap();
    db.set_change_log_capacity(3);

    for i in 0..10 {
        db.execute(&format!("CREATE (:N {{i: {i}}})")).unwrap();
    }

    let log = db.change_log();
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log.capacity(), 3);
    assert_eq!(log.dropped(), 7);
    // Sequence numbers keep counting, so a reader can see the gap.
    assert_eq!(log.first_sequence(), Some(8));
    let held: Vec<u64> = log.snapshot().iter().map(|e| e.sequence).collect();
    assert_eq!(held, vec![8, 9, 10]);
    // Asking for entries after one that was dropped returns what is left.
    assert_eq!(log.since(2).len(), 3);
    assert_eq!(log.since(9).len(), 1);
}

#[test]
fn the_default_capacity_caps_a_long_running_database() {
    use siafudb_core::DEFAULT_CHANGE_LOG_CAPACITY;

    let db = SiafuDB::in_memory().unwrap();
    let extra = 25;
    for _ in 0..(DEFAULT_CHANGE_LOG_CAPACITY + extra) {
        db.execute("MATCH (n:Nothing) SET n.x = 1").unwrap();
    }

    let log = db.change_log();
    let log = log.lock().unwrap();
    assert_eq!(log.len(), DEFAULT_CHANGE_LOG_CAPACITY);
    assert_eq!(log.dropped(), extra as u64);
}

#[test]
fn shrinking_the_capacity_drops_at_once_and_zero_keeps_nothing() {
    let db = SiafuDB::in_memory().unwrap();
    for i in 0..5 {
        db.execute(&format!("CREATE (:N {{i: {i}}})")).unwrap();
    }
    db.set_change_log_capacity(2);
    {
        let log = db.change_log();
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log.first_sequence(), Some(4));
    }

    db.set_change_log_capacity(0);
    db.execute("CREATE (:N {i: 99})").unwrap();
    let log = db.change_log();
    let log = log.lock().unwrap();
    assert!(log.is_empty());
    assert_eq!(log.first_sequence(), None);
    assert_eq!(log.dropped(), 6);
}
