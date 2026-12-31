#[cfg(test)]
mod properties {
    use super::super::*;
    use car_policy::plug::{Hook, HookFailed, Plug};

    struct NoLinks;
    impl Links for NoLinks {
        fn is_symlink(&self, _: &Path) -> bool {
            false
        }
    }

    #[derive(Clone, Copy)]
    enum Outcome {
        Defer,
        Hold,
        Error,
        Panic,
    }

    impl Plug for Outcome {
        fn claim_ledger(
            &self,
            ledger: &mut dyn Ledger,
            _: &Value,
            _: f64,
            _: &[Point],
        ) -> Hook<Alternative> {
            ledger
                .execute("INSERT INTO other.t VALUES (2)", &[])
                .unwrap();
            assert!(
                ledger
                    .execute("INSERT INTO main.t VALUES (9)", &[])
                    .is_err()
            );
            match self {
                Self::Defer => Ok(Answer::Defer),
                Self::Hold => Ok(Answer::Is(Alternative::Hold)),
                Self::Error => Err(HookFailed),
                Self::Panic => panic!("ledger broke after writing"),
            }
        }
    }

    #[test]
    fn savepoint_outcomes_leave_outer_transaction_and_remove_authorizer() {
        for outcome in [
            Outcome::Defer,
            Outcome::Hold,
            Outcome::Error,
            Outcome::Panic,
        ] {
            for carried in [&[][..], &[Point::Records][..]] {
                let connection = Connection::open_in_memory().unwrap();
                connection.execute_batch("ATTACH ':memory:' AS other; CREATE TABLE other.t (x); CREATE TABLE main.t (x); BEGIN IMMEDIATE; INSERT INTO main.t VALUES (1)").unwrap();
                let plug = Guarded::new(Box::new(outcome));
                let held = ledger_holds(
                    &connection,
                    &plug,
                    &NoLinks,
                    &car_machine::json::NULL,
                    1.0,
                    carried,
                )
                .unwrap();
                let broke = matches!(outcome, Outcome::Error | Outcome::Panic);
                assert_eq!(
                    held,
                    matches!(outcome, Outcome::Hold) || broke && !carried.is_empty()
                );
                assert!(!connection.is_autocommit());
                let count: i64 = connection
                    .query_row("SELECT count(*) FROM other.t", [], |row| row.get(0))
                    .unwrap();
                assert_eq!(count, i64::from(matches!(outcome, Outcome::Defer)));
                connection
                    .execute_batch("INSERT INTO main.t VALUES (3); COMMIT")
                    .unwrap();
                assert!(connection.is_autocommit());
                assert_eq!(
                    connection
                        .query_row("SELECT sum(x) FROM main.t", [], |row| row.get::<_, i64>(0))
                        .unwrap(),
                    4
                );
            }
        }
    }

    #[test]
    fn unwinding_the_scopes_uninstalls_authorizer_before_rolling_back_savepoint() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE TABLE main.t (x); ATTACH ':memory:' AS other; CREATE TABLE other.t (x); BEGIN IMMEDIATE; INSERT INTO main.t VALUES (1)").unwrap();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _savepoint = Savepoint::begin(&connection).unwrap();
            let mut judge = Judge {
                attached: Vec::new(),
                links: &NoLinks,
            };
            let authorizer = Authorizer::install(&connection, &mut judge);
            authorizer
                .handle()
                .execute("INSERT INTO other.t VALUES (2)", &[])
                .unwrap();
            panic!("unwind the scopes");
        }));
        assert!(outcome.is_err());
        assert!(!connection.is_autocommit());
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM other.t", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        connection
            .execute_batch("INSERT INTO main.t VALUES (3); COMMIT")
            .unwrap();
        assert!(connection.is_autocommit());
    }
}
