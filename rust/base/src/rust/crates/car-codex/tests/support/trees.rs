//! A fixed-seed oracle built from the generated parent indexes, independent of pairing.
use super::desktop::{Stand, main_path, row};
use car_codex::{pairing, system::System};
use car_machine::json::Map;

struct Seed(u64);
impl Seed {
    fn pick(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 as usize % n
    }
}

pub fn trees(signed: &str) {
    let path = r"C:\fixture\codex.exe";
    let app = main_path("26.1218.6710.0");
    let helper = app.replace("ChatGPT.exe", r"resources\helper.exe");
    let mut rng = Seed(0x851218);
    let mut positive = 0;
    let start = std::time::Instant::now();
    for case in 0..2000 {
        let count = 1 + rng.pick(6);
        let mut nodes = vec![(0, false)];
        let mut engines = vec![];
        for _ in 0..count {
            let mut parent = rng.pick(nodes.len());
            for _ in 0..rng.pick(5) {
                nodes.push((parent, false));
                parent = nodes.len() - 1;
            }
            nodes.push((parent, true));
            engines.push(nodes.len() - 1);
        }
        let target = engines[rng.pick(count)];
        let issue = rng.pick(12);
        let broken = if issue == 1 || issue == 2 {
            1 + rng.pick(nodes.len() - 1)
        } else {
            0
        };
        let mut lineage = target;
        let mut reachable = true;
        while lineage != 0 {
            if lineage == broken {
                reachable = false;
            }
            lineage = nodes[lineage].0;
        }
        let pid = |i: usize| 10 + i as i64;
        let mut rows = vec![row(10, 1, &app, 100, true)];
        for (i, &(parent, engine)) in nodes.iter().enumerate().skip(1) {
            if issue == 1 && i == broken {
                continue;
            }
            let born = if issue == 2 && i == broken {
                9999
            } else {
                pid(i) * 10
            };
            // Missing parent rows must leave just one possible main, as in the premise.
            rows.push(row(
                pid(i),
                pid(parent),
                if engine {
                    path
                } else if broken != 0 {
                    &helper
                } else {
                    &app
                },
                born,
                !engine,
            ));
        }
        rows.push(row(90, 1, path, 900, false));
        let wanted = pid(target);
        let locks = match issue {
            3 => vec![],
            4 => vec![(90, 900)],
            5 => vec![(wanted, wanted * 10), (90, 900)],
            6 => vec![(wanted, wanted * 10 + 1)],
            _ => vec![(wanted, wanted * 10)],
        };
        let holders = match case % 4 {
            0 => vec![],
            1 => vec![pid(engines[rng.pick(count)])],
            2 => engines.iter().take(2).map(|&i| pid(i)).collect(),
            _ => engines.iter().map(|&i| pid(i)).collect(),
        };
        let mut stand = Stand::new(rows, &holders);
        stand.set_lock("thread.lock", locks);
        let id = pairing::bind_inventory(&stand, &stand.rows, path, false, &mut Map::new(), || {
            stand.resource_users(&["state_5.sqlite".into()])
        });
        let loaded = id.is_ok_and(|app| {
            let (writer, _) =
                pairing::conversation_writer(&stand, &stand.rows, &app, "thread.lock").unwrap();
            writer.as_deref() == Some(path)
        });
        let expected = reachable && !(3..=6).contains(&issue);
        assert_eq!(
            loaded, expected,
            "seed 0x851218 case {case}, {nodes:?}, target {target}, broken {broken}, issue {issue}, databases {holders:?}"
        );
        positive += usize::from(expected);
        // Keep the original 2,000 cases intact. On generated trees with a
        // separate CLI, also try the same outsider as a verified local peer.
        if issue == 4 {
            stand.rows.pop();
            stand.rows.push(row(90, 1, signed, 900, false));
            stand.signed_engines.push(signed.into());
            stand.client_listener = Some((10, 90));
            let app = stand.process_identity(&10.into()).unwrap();
            for fault in 0..5 {
                stand.refused = (fault == 1).then_some(90);
                stand.client_listener = Some(if fault == 4 {
                    (90, 10)
                } else {
                    (if fault == 2 { 11 } else { 10 }, 90)
                });
                stand.set_lock(
                    "thread.lock",
                    vec![(90, if fault == 3 { 901 } else { 900 })],
                );
                let (writer, _) =
                    pairing::conversation_writer(&stand, &stand.rows, &app, "thread.lock").unwrap();
                assert_eq!(
                    writer.is_some(),
                    fault == 0,
                    "local peer case {case}, fault {fault}"
                );
            }
        }
    }
    assert!((500..1500).contains(&positive));
    println!("2,000 trees, {positive} loaded in {:?}", start.elapsed());
}
