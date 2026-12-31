use car_store::journal::{Event, event};
use rusqlite::Connection;

#[test]
fn journal_retention_applies_even_when_no_recovery_is_running() {
    let db = Connection::open_in_memory().unwrap();
    car_store::schema::create_schema(&db).unwrap();
    let start = 1_700_000_000.0;
    for offset in 0..5000 {
        event(&db, start + offset as f64, "paused", Event::default()).unwrap();
    }
    // First activity after a long absence. No pending rows can protect old entries.
    let now = start + 92.0 * 86400.0;
    event(&db, now, "paused", Event::default()).unwrap();
    let counts: (i64, i64) = db
        .query_row(
            "SELECT count(*), sum(at < ?) FROM events",
            [now - 90.0 * 86400.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (1, 0), "(retained, over 90 days) after a write");
}
