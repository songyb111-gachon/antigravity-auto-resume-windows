use super::*;
use std::hint::black_box;
use std::sync::Barrier;
use std::time::Instant;

#[test]
#[ignore = "R8 baseline, run alone with --ignored --nocapture"]
fn nanoseconds_per_plug_call() {
    const CALLS: u128 = 10_000;
    let home = Home::new("latency");
    let plug = home.plain();
    let row = car_machine::json::from_str(r#"{"record_id":"own","phase":"claim"}"#).unwrap();
    type Call<'a> = (&'static str, &'a (dyn Fn() + Sync + 'a));
    let calls: [Call<'_>; 3] = [
        ("wants", &|| {
            black_box(plug.wants(Point::Gates).unwrap());
        }),
        ("gate", &|| {
            black_box(plug.gate("consent", &row, &Value::Null).unwrap());
        }),
        ("claim_ledger", &|| {
            black_box(
                plug.claim_ledger(&mut Absent, &row, NOW, &[Point::Records])
                    .unwrap(),
            );
        }),
    ];
    for (name, call) in calls {
        for _ in 0..100 {
            call();
        }
        for n in [1, 4] {
            let ready = Barrier::new(n + 1);
            let start = Barrier::new(n + 1);
            let elapsed = std::thread::scope(|scope| {
                let workers: Vec<_> = (0..n)
                    .map(|_| {
                        scope.spawn(|| {
                            ready.wait();
                            start.wait();
                            for _ in 0..CALLS {
                                call();
                            }
                        })
                    })
                    .collect();
                ready.wait();
                let before = Instant::now();
                start.wait();
                for worker in workers {
                    worker.join().unwrap();
                }
                before.elapsed()
            });
            println!(
                "{name} {n}: {} ns/call",
                elapsed.as_nanos() / (n as u128 * CALLS)
            );
        }
    }
}
