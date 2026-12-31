//! Transaction outcomes and lock boundaries, exercised through the store's existing acquisition seam.

#[cfg(test)]
mod properties {
    use super::super::*;
    use std::sync::mpsc;

    fn count(connection: &Connection) -> i64 {
        connection
            .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn abandoning_a_guard_rolls_back_even_without_a_panic() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE TABLE t (x)").unwrap();
        {
            let _tx = Tx::begin(&connection, Begin::Immediate).unwrap();
            connection
                .execute_batch("INSERT INTO t VALUES (1)")
                .unwrap();
            assert!(!connection.is_autocommit());
        }
        assert!(connection.is_autocommit());
        assert_eq!(count(&connection), 0);
    }

    #[test]
    fn transaction_outcomes_restore_autocommit() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE t (x UNIQUE)")
            .unwrap();
        for statement in [Begin::Deferred, Begin::Immediate] {
            let before = count(&connection);
            begin(&connection, statement, |connection| {
                assert!(!connection.is_autocommit());
                connection.execute_batch("INSERT INTO t VALUES (1)")?;
                Ok(())
            })
            .unwrap();
            assert!(connection.is_autocommit());
            assert_eq!(count(&connection), before + 1);
            let refused = begin(&connection, statement, |connection| -> Result<()> {
                connection.execute_batch("INSERT INTO t VALUES (2)")?;
                Err(Error::store("body refused"))
            })
            .unwrap_err();
            assert_eq!(refused.message(), "body refused");
            assert!(connection.is_autocommit());
            assert_eq!(count(&connection), before + 1);
            let refused = begin(&connection, statement, |connection| {
                connection.execute_batch("INSERT INTO t VALUES (3); INSERT INTO t VALUES (1)")?;
                Ok(())
            })
            .unwrap_err();
            assert_eq!(refused.message(), "State transaction failed");
            assert!(connection.is_autocommit());
            assert_eq!(count(&connection), before + 1);
            connection.execute_batch("DELETE FROM t").unwrap();
        }
    }

    #[test]
    fn failed_commit_rolls_back_deferred_constraints() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE p (id PRIMARY KEY); CREATE TABLE t (x REFERENCES p(id) DEFERRABLE INITIALLY DEFERRED)").unwrap();
        let refused = begin(&connection, Begin::Immediate, |connection| {
            connection.execute_batch("INSERT INTO t VALUES (1)")?;
            assert_eq!(count(connection), 1);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(refused.message(), "State transaction failed");
        assert!(connection.is_autocommit());
        assert_eq!(count(&connection), 0);
    }

    #[test]
    fn failed_nested_begin_preserves_the_existing_rollback_rule() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE t (x); BEGIN; INSERT INTO t VALUES (1)")
            .unwrap();
        let refused = begin(&connection, Begin::Immediate, |_| -> Result<()> {
            panic!("a failed acquisition must not run the body")
        })
        .unwrap_err();
        assert_eq!(refused.message(), "State transaction failed");
        assert!(connection.is_autocommit());
        assert_eq!(count(&connection), 0);
    }

    #[test]
    fn deferred_acquisition_does_not_reserve_a_writer() {
        let folder =
            std::env::temp_dir().join(format!("car-v0629-r3-read-lock-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("state.sqlite");
        let connection = Connection::open(&file).unwrap();
        connection.execute_batch("CREATE TABLE t (x)").unwrap();
        let writer = Connection::open(&file).unwrap();
        writer.busy_timeout(Duration::ZERO).unwrap();
        begin(&connection, Begin::Deferred, |connection| {
            writer.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (1); COMMIT")?;
            assert_eq!(count(connection), 1);
            writer.execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (2)")?;
            assert_eq!(
                writer
                    .execute_batch("COMMIT")
                    .unwrap_err()
                    .sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
            assert_eq!(count(connection), 1);
            Ok(())
        })
        .unwrap();
        assert!(connection.is_autocommit());
        writer.execute_batch("COMMIT").unwrap();
        assert_eq!(count(&connection), 2);
        drop(writer);
        drop(connection);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn immediate_reserves_before_body_and_releases_afterwards() {
        let folder = std::env::temp_dir().join(format!("car-v0629-r3-lock-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("state.sqlite");
        let connection = Connection::open(&file).unwrap();
        connection.execute_batch("CREATE TABLE t (x)").unwrap();
        let (ask, start) = mpsc::channel();
        let (tell, answer) = mpsc::channel();
        let other = std::thread::spawn(move || {
            let writer = Connection::open(file).unwrap();
            writer.busy_timeout(Duration::ZERO).unwrap();
            start.recv().unwrap();
            let refused = writer.execute_batch("BEGIN IMMEDIATE").unwrap_err();
            assert_eq!(
                refused.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
            tell.send(()).unwrap();
            start.recv().unwrap();
            writer
                .execute_batch("BEGIN IMMEDIATE; INSERT INTO t VALUES (2); COMMIT")
                .unwrap();
        });
        begin(&connection, Begin::Immediate, |connection| {
            ask.send(()).unwrap();
            answer.recv_timeout(Duration::from_secs(10)).unwrap();
            connection.execute_batch("INSERT INTO t VALUES (1)")?;
            Ok(())
        })
        .unwrap();
        assert!(connection.is_autocommit());
        ask.send(()).unwrap();
        other.join().unwrap();
        assert_eq!(count(&connection), 2);
        drop(connection);
        std::fs::remove_file(folder.join("state.sqlite")).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
