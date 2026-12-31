use super::*;

#[test]
fn a_busy_attached_ledger_does_not_stop_a_main_write() {
    let file = std::env::temp_dir().join(format!("product-ledger-{}.db", std::process::id()));
    let held = Connection::open(&file).unwrap();
    held.execute_batch("CREATE TABLE charges(n);").unwrap();
    let core = Connection::open_in_memory().unwrap();
    core.busy_timeout(Duration::ZERO).unwrap();
    core.execute("ATTACH ? AS ledger", [file.to_str().unwrap()])
        .unwrap();
    held.execute_batch("BEGIN IMMEDIATE").unwrap();
    let calls = std::cell::Cell::new(0);
    let refused = begin_with(&core, Begin::Immediate, false, |_| {
        calls.set(calls.get() + 1);
        Ok(())
    });
    let wrote = begin_with(&core, Begin::Immediate, true, |db| {
        calls.set(calls.get() + 1);
        db.execute_batch("CREATE TABLE main.saved(n)")?;
        Ok(())
    });
    let selected = Connection::open_in_memory().unwrap();
    selected.busy_timeout(Duration::ZERO).unwrap();
    selected
        .execute("ATTACH ? AS ledger", [file.to_str().unwrap()])
        .unwrap();
    let actual = begin(&selected, Begin::Immediate, |_| Ok(()));
    drop(selected);
    held.execute_batch("ROLLBACK").unwrap();
    drop(held);
    drop(core);
    std::fs::remove_file(file).unwrap();
    let names = include!("../../../car-brand/src/product.in");
    assert_eq!(
        actual.is_ok(),
        names
            .entries()
            .any(|row| row == ("retry_busy_ledger", "yes"))
    );
    assert!(refused.is_err());
    assert!(wrote.is_ok());
    assert_eq!(calls.get(), 1);
}
