//! What SQLite holds in this process, by its own counter: one number for the watcher's number line (car-watcher
//! `numbers`, v0.6.28). Nothing of any database is read.

/// SQLite's two memory counters, every connection's of this process together: (bytes held now, the most held since the
/// mark was last reset). `reset` sets the mark to what is held now; only the soak's probe asks that.
pub(crate) fn counters(reset: bool) -> (i64, i64) {
    // SAFETY: both read SQLite's own counters; the argument only says whether the mark is reset.
    unsafe {
        (
            rusqlite::ffi::sqlite3_memory_used(),
            rusqlite::ffi::sqlite3_memory_highwater(i32::from(reset)),
        )
    }
}

/// The bytes every connection of this process holds together (`sqlite3_memory_used`), or None where SQLite counts none:
/// the watcher always has its state open, so a 0 there is no reading.
pub fn held() -> Option<u64> {
    let (used, _most) = counters(false);
    u64::try_from(used).ok().filter(|used| *used > 0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_open_connection_is_counted() {
        let connection = rusqlite::Connection::open_in_memory().expect("a database");
        connection
            .execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (1)")
            .expect("a table");
        assert!(super::held().is_some_and(|bytes| bytes > 1024));
    }

    #[test]
    fn asking_what_is_held_leaves_the_high_water_mark() {
        // Beside other tests, which may reset it (the probe's) or hold more: a pair they disturbed is taken again.
        for _ in 0..20 {
            let connection = rusqlite::Connection::open_in_memory().expect("a database");
            connection
                .execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (zeroblob(8000000))")
                .expect("a large row");
            drop(connection);
            let (_, before) = super::counters(false);
            let held = super::held().unwrap_or(0);
            let (_, after) = super::counters(false);
            if after >= before && before > 8_000_000 && held < 8_000_000 {
                return;
            }
        }
        panic!("the mark did not outlast a reading");
    }
}
