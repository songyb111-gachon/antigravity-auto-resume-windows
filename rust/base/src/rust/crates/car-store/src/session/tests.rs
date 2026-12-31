use super::*;

#[test]
fn a_panic_in_a_body_rolls_back() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("CREATE TABLE t (x INTEGER)")
        .unwrap();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = begin(&connection, Begin::Immediate, |connection| -> Result<()> {
            connection
                .execute_batch("INSERT INTO t VALUES (1)")
                .unwrap();
            panic!("a body that panics");
        });
    }));
    assert!(caught.is_err());
    assert!(
        connection.is_autocommit(),
        "the transaction was rolled back"
    );
    let count: i64 = connection
        .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
    begin(&connection, Begin::Immediate, |_| Ok(())).unwrap();
}

#[test]
fn stamps() {
    assert_eq!(utc_stamp(0.0), "19700101T000000Z");
    assert_eq!(utc_stamp(1_764_000_000.5), "20251124T160000Z");
    assert_eq!(utc_stamp(951_782_400.0), "20000229T000000Z");
}
