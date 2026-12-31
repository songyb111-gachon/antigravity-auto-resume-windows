use super::*;

#[test]
fn replacement_refunds_only_the_unsent_claim() {
    let home = scratch("image");
    let s = &home.0;
    let id = series(s);
    assert!(occur(s, &id));
    s.writing(|db| {
        super::super::sql::exec(
            db,
            "UPDATE records SET state='in_flight',claimed_at=?,claims=1",
            &[Value::Float(NOW)],
        )?;
        for at in [NOW - 3600., NOW] {
            s.record_spend(
                db,
                "main",
                &string("prompt_queue"),
                &string(THREAD),
                &Value::Null,
                &Value::Float(at),
            )?;
        }
        Ok(())
    })
    .unwrap();
    let key = string(&"b".repeat(64));
    s.prompt_moved(
        &key,
        &string("waiting"),
        &Value::Null,
        &Value::Null,
        &string("usage"),
        &string("usage_recheck_failed"),
    )
    .unwrap();
    moved(s, "released");
    let rows = s.records_on(&string(THREAD)).unwrap();
    assert_eq!(rows[0]["state"], string("waiting"));
    assert_eq!(rows[0]["claims"], int(0));
    assert_eq!(rows[0]["claimed_at"], Value::Null);
    assert_eq!(s.prompt(&id).unwrap().unwrap()["sent_count"], int(0));
    assert_eq!(
        s.writing(|db| super::super::sql::number(
            db,
            "SELECT count(*) FROM spend WHERE at>=1800000000",
            &[]
        ))
        .unwrap(),
        0
    );
    assert_eq!(
        s.writing(|db| super::super::sql::number(db, "SELECT count(*) FROM spend", &[]))
            .unwrap(),
        1
    );
}
