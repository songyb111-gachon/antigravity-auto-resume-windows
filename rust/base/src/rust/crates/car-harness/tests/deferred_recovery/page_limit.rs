//! One whole walk is one request over budget, including the item-order proof.
use super::*;
use car_machine::{compat::loads, json::Value, pyval};
use car_policy::classify::gates::decode_gates;

struct Long(AtomicUsize, String, History);
impl Tables for Long {
    fn tables(&self, kind: &'static Kind, scope: &Scope) -> car_codex::Result<Connection> {
        assert!(scope.after.is_none());
        if scope.threads[0] != self.1 {
            return self.2.tables(kind, scope);
        }
        let got=documented::LiveProbe.scripted_tables(kind,scope,|method,params|{
            self.0.fetch_add(1,SeqCst);
            let p=params.into_object().unwrap();
            let desc=pyval::is(&p["sortDirection"],"desc");
            let (rows,more)=if method=="thread/turns/list"{
                let offset=p.get("cursor").and_then(pyval::text).map_or(0,|s|s.parse::<usize>().unwrap());
                let count=if p["limit"]==Value::from(1){1}else{16};
                let rows=(offset..offset+count).map(|n|{
                    let index=if desc{480-n}else{n+1};
                    let started=1700000000+index*2;
                    format!(r#"{{"id":"90000000-0000-7000-8000-{index:012}","status":"completed","startedAt":{started},"completedAt":{},"error":null}}"#,started+1)
                }).collect::<Vec<_>>();
                (rows,(offset+count<480).then_some(offset+count))
            }else{
                assert_eq!(method,"thread/items/list");
                let id=pyval::text(&p["turnId"]).unwrap();
                let multi=id.ends_with("-000000000001");
                let mut rows=vec![format!(r#"{{"type":"agentMessage","id":"item-{id}"}}"#)];
                if multi{rows.push(r#"{"type":"agentMessage","id":"last"}"#.to_owned());}
                if desc{rows.reverse();rows.truncate(1);}
                (rows,(desc && multi).then_some(1))
            };
            let cursor=more.map_or_else(||"null".into(),|n|format!(r#""{n}""#));
            Ok(loads(&format!(r#"{{"data":[{}],"nextCursor":{cursor}}}"#,rows.join(","))).unwrap())
        });
        assert_eq!(
            got.as_ref().err(),
            Some(&car_codex::Error::Adapter("page_budget"))
        );
        got
    }
}

#[test]
fn the_513th_call_is_refused_and_only_that_record_explains_the_limit() {
    let _guard = SWITCH.lock().unwrap_or_else(|p| p.into_inner());
    documented::set_on(true);
    let mut w = World::new("page-limit", &|_, _, _| Arc::new(Guarded::null()));
    let id = w.new_conversation();
    let other = w.new_conversation();
    let root = w.codex(|db| {
        db.fail_usage(&id, BASE, BASE + 3600.);
        db.fail_usage(&other, BASE, BASE + 7200.);
        db.root.clone()
    });
    let history = Arc::new(Long(
        AtomicUsize::new(0),
        id.clone(),
        History(root.clone(), AtomicUsize::new(0)),
    ));
    let clock = w.clock.clone();
    let src = LocalSource::new(Arc::new(PolicyOs), root.to_str().unwrap(), None)
        .unwrap()
        .with_documented(Some(history.clone()))
        .with_read_clock(Arc::new(move || clock.now()), 1000);
    w.engine.source = Box::new(CodexSource(src.clone()));
    let tick = |w: &mut World, seconds| {
        w.clock.turn(seconds);
        src.begin_documented_look(false);
        w.tick(0.);
    };
    tick(&mut w, 1.);
    Connection::open(root.join("thread_history_2.sqlite"))
        .unwrap()
        .execute_batch("CREATE TABLE thread_turns(thread_id)")
        .unwrap();
    for by in [3700., 30., 30.] {
        tick(&mut w, by);
    }
    assert_eq!(w.sim.sends.load(SeqCst), 0);
    assert_eq!(history.0.load(SeqCst), 512);
    let records = w.store.all_records().unwrap();
    let row = records
        .iter()
        .find(|r| r["thread_id"] == Value::from(id.as_str()))
        .unwrap();
    let neighbor = records
        .iter()
        .find(|r| r["thread_id"] == Value::from(other.as_str()))
        .unwrap();
    assert_ne!(neighbor["last_error"], Value::from("history_page_budget"));
    assert_eq!(row["last_error"], Value::from("history_page_budget"));
    assert_eq!(
        decode_gates(&row["gate_eval"])
            .or_unknown("engine_compatible")
            .1,
        "projection_table_missing"
    );
    tick(&mut w, 60.);
    assert_eq!(history.0.load(SeqCst), 512);
    tick(&mut w, 60.);
    assert_eq!(history.0.load(SeqCst), 1024);
    assert_eq!(w.sim.sends.load(SeqCst), 0);
    documented::set_on(false);
}
