//! How long the relay's last look at a very long conversation takes. It is made while the store's write lock is held, and the
//! lock is held four seconds at most (`antigravity-plugin` `HOLD`): a look that never ends in time would put the send off for ever.
mod app;
mod world;
use app::*;
use std::time::Instant;

#[test]
#[ignore = "a measurement: cargo test --release -p antigravity-io --test long_talk -- --ignored --nocapture"]
fn the_last_look_at_a_very_long_conversation() {
    // The transcript may be 32 MiB at most; a longer one is not read at all.
    for (turns, words) in [(500, 2_000), (4_000, 2_000), (2_000, 14_500), (25_000, 300)] {
        let app = App::new(&format!("long-talk-{turns}-{words}"));
        let mut talk = Talk::new(1, &[]);
        for turn in 0..turns {
            let at = EVENING - 1_000_000.0 + f64::from(turn) * 20.0;
            talk.push(14, at, "Go on.", None);
            talk.push(15, at + 2.0, &"word ".repeat(words / 5), None);
        }
        let limit = Error::Limit(GEMINI, EVENING + 3600.0);
        talk.turn(EVENING, "Go on.", Some(limit));
        let steps = app.steps(&talk.id);
        steps.execute_batch("BEGIN").unwrap();
        app.put_steps(&steps, &talk.steps);
        steps.execute_batch("COMMIT").unwrap();
        app.put_lines(&talk, &talk.steps);
        app.put_summary(&app.summaries(), &talk);
        let size = std::fs::metadata(app.transcript(&talk.id)).unwrap().len();
        let desktop = app.desktop();
        let mut took = Vec::new();
        for _ in 0..5 {
            let began = Instant::now();
            assert!(desktop.unmarked_stop(&talk.id, MARK).is_some());
            took.push(began.elapsed().as_millis());
        }
        println!("{turns} turns, {} MB: {took:?} ms", size / 1_000_000);
        assert!(took.iter().min().unwrap() < &2_000);
    }
}
