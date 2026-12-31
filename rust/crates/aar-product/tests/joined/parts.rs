use crate::{app::*, evening::*};
use antigravity_cli::Program;
use antigravity_io::{
    clock::{Clock, SystemClock},
    meter::Reading,
};
use app_contract::{
    error::Answer,
    evidence::QuotaKey,
    ids::{PoolId, Time},
};
use car_appjoin::{Filled, hands::Did};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn the_meter_answers_from_the_last_reading_and_only_its_question_starts_another() {
    let files = App::new("cached");
    files.write(&Talk::stopped(1));
    let root = &files.scene.root;
    // A regular file with no executable code, trusted when it is found and never again: no command is started.
    let fake = root.join("agy.exe");
    std::fs::write(&fake, b"fixture").unwrap();
    let looks = AtomicUsize::new(0);
    let trust = move |_: &_, _: &_| looks.fetch_add(1, Ordering::Relaxed) == 0;
    let program = Arc::new(Program::named(&fake, root, root, trust).unwrap());
    let standard = aar_product::Standard::new(program.clone());
    let parts = standard.parts(&files.home(), root).unwrap();
    let check = || {
        let mut seen = None;
        parts.app.with(&mut |app| {
            let key = QuotaKey {
                pool: PoolId::lit("gemini"),
                owner: Answer::of(None, "not_said"),
            };
            let usage = app.meter.unwrap().usage(&parts.scope, &key).unwrap();
            seen = Some(usage.live.and_then(|live| live.some_left()));
        });
        seen.unwrap()
    };
    // Who looks at a conversation or at what runs asks nothing about the quota.
    parts.app.with(&mut |app| assert!(app.meter.is_some()));
    let glance = standard.newest();
    assert!(!glance.refreshing && glance.trouble.is_none());
    // The engine asked: `agy` is to be read, beside the look and not in it.
    assert!(matches!(check(), Answer::Unknown(_)));
    let begun = Instant::now();
    while standard.newest().trouble.is_none() {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    let now = SystemClock.wall();
    for (age, remaining, expected) in [
        (600., 1., None),
        (10., 0., Some(false)),
        (0., 1., Some(true)),
    ] {
        let time = Time::new(now - age).unwrap();
        let output = serde_json::json!({"command":{"data":{"groups":[{"buckets":[
            {"id":"gemini-5h","window":"5h","remaining_fraction":remaining},
            {"id":"gemini-weekly","window":"weekly","remaining_fraction":1.0},
            {"id":"3p-5h","window":"5h","remaining_fraction":1.0},
            {"id":"3p-weekly","window":"weekly","remaining_fraction":1.0}
        ]}]}}});
        program.observe_reading(
            time,
            Reading::from_output(output.to_string().as_bytes(), time),
        );
        let got = match check() {
            Answer::Known(v) => Some(v),
            Answer::Unknown(_) => None,
        };
        assert_eq!(got, expected, "age {age}");
    }
}

#[test]
fn the_relay_will_not_start_a_program_or_answer_a_hook() {
    let evening = Evening::new("transport");
    let parts = evening.parts();
    for act in [
        Filled::Reply(Vec::new()),
        Filled::Write {
            to: app_contract::traits::Place::Helper(1),
            body: Vec::new(),
        },
        Filled::Start {
            program: String::new(),
            arguments: Vec::new(),
            environment: Vec::new(),
            folder: String::new(),
            home: None,
        },
    ] {
        assert!(matches!(parts.hands.act(&act), Did::Untouched(_)));
    }
}

#[test]
fn claims_and_foreign_receipts_cannot_be_reused() {
    use app_antigravity::relay::document::{REQUEST_FORMAT, RESULT_FORMAT};
    use app_contract::traits::Claim;
    use serde_json::json;
    use std::{fs, time::Duration};
    let evening = Evening::new("bindings");
    // A relay predating requests_bound still needs the same binding checks.
    evening.files.beat(evening.clock.get() - 1.);
    let files = &evening.files;
    let parts = evening.parts();
    let now = evening.clock.get();
    let name = "0123456789abcdef0123456789abcdef";
    let home =
        antigravity_io::home::key(app_antigravity::relay::name::HomeKind::Relay, &files.home())
            .unwrap();
    let mut row = json!({"format":REQUEST_FORMAT,"request_id":name,"conversation_id":id(1).as_str(),
        "text":format!("Continue. {MARK}"),"relay_identity":[7,EVENING-60.0],"target_home_key":home,
        "created_at":now,"expires_at":now+30.});
    let file = format!("requests\\{name}.json");
    let answer_at = format!("results\\{name}.json");
    let act = |doc: &serde_json::Value| Filled::Publish {
        file: file.clone(),
        answer_at: answer_at.clone(),
        claim: Claim {
            make: format!("claims\\{name}"),
            body: Vec::new(),
        },
        body: doc.to_string().into_bytes(),
    };
    for (key, value) in [
        ("target_home_key", json!("a".repeat(64))),
        ("relay_identity", json!([8, EVENING - 60.0])),
        ("conversation_id", json!(id(2).as_str())),
        ("model", json!(GEMINI)),
    ] {
        let mut wrong = row.clone();
        wrong[key] = value;
        assert!(
            matches!(parts.hands.act(&act(&wrong)), Did::Untouched(_)),
            "{key}"
        );
        assert!(!files.scene.at(&file).exists());
    }
    let Did::Done(waiting) = parts.hands.act(&act(&row)) else {
        panic!("published")
    };
    assert!(matches!(parts.hands.act(&act(&row)), Did::Unclear(_)));
    row["format"] = json!(RESULT_FORMAT);
    row["outcome"] = json!("sent");
    row["finished_at"] = json!(now + 1.);
    row["relay_identity"] = json!([8, EVENING - 60.0]);
    fs::write(files.scene.at(&answer_at), row.to_string()).unwrap();
    // Another relay's "sent" is nobody's answer here. What comes back is our own word, by our own marker: nobody began.
    let end = waiting.reply(Duration::ZERO).expect("taken back");
    let end: serde_json::Value = serde_json::from_slice(&end.bytes).unwrap();
    assert_eq!(
        (&end["outcome"], &end["relay_identity"]),
        (&json!("expired"), &json!([7, EVENING - 60.0]))
    );
    assert!(!files.scene.at(&file).exists());
    assert!(files.scene.at(&format!("claims\\{name}")).exists());

    // Where the marker is not ours a relay may have begun, and that is not called "nothing was sent".
    let other = "fedcba9876543210fedcba9876543210";
    row["format"] = json!(REQUEST_FORMAT);
    row["request_id"] = json!(other);
    row["relay_identity"] = json!([7, EVENING - 60.0]);
    for key in ["outcome", "finished_at"] {
        row.as_object_mut().unwrap().remove(key);
    }
    let Did::Done(waiting) = parts.hands.act(&Filled::Publish {
        file: file.replace(name, other),
        answer_at: answer_at.replace(name, other),
        claim: Claim {
            make: format!("claims\\{other}"),
            body: Vec::new(),
        },
        body: row.to_string().into_bytes(),
    }) else {
        panic!("published")
    };
    fs::write(files.scene.at(&format!("claims\\{other}")), []).unwrap();
    assert!(waiting.reply(Duration::ZERO).is_none());
}
