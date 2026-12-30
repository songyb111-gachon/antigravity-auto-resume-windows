//! No message for later is written for a conversation of `agy`'s.
use super::*;
use antigravity_cli::is_cli_conversation;

fn list(root: &Path, number: u32, source: &str, parent: &str) {
    let db = App::writer(root.join("conversation_summaries.db"));
    let _ = db.execute_batch("ALTER TABLE conversation_summaries ADD COLUMN source TEXT");
    db.execute(
        "INSERT INTO conversation_summaries(conversation_id,parent_conversation_id,nesting_depth,status,step_count,last_user_input_step_index,not_fully_idle,killed,source) VALUES(?1,?2,0,'CASCADE_RUN_STATUS_IDLE',2,-1,0,0,?3)",
        [app::id(number).as_str(), parent, source],
    )
    .unwrap();
}

#[test]
fn a_conversation_of_agys_is_told_from_the_desktops() {
    let a = setup("normal", false);
    let both = a.scene.root.join(".gemini");
    let (desktop, cli) = (both.join("antigravity"), both.join("antigravity-cli"));
    let is_cli = |number| is_cli_conversation(&desktop, &app::id(number));
    assert!(is_cli(1), "agy lists it");
    assert!(!is_cli(9), "nobody knows it");

    list(&desktop, 10, "", "");
    list(&desktop, 11, "CORTEX_TRAJECTORY_SOURCE_CLI", "");
    list(&desktop, 12, "", "");
    fs::write(cli.join(format!("conversations/{}.db", app::id(12))), []).unwrap();
    list(
        &desktop,
        13,
        "CORTEX_TRAJECTORY_SOURCE_CLI",
        app::id(11).as_str(),
    );
    assert!(!is_cli(10), "the desktop's own");
    assert!(is_cli(11), "the desktop says it is agy's");
    assert!(is_cli(12), "agy has files of it");
    assert!(!is_cli(13), "a subagent is not listed");

    // A store of agy's that cannot be read holds back all but the desktop's own.
    let summaries = cli.join("conversation_summaries.db");
    for side in ["-wal", "-shm"] {
        let _ = fs::remove_file(cli.join(format!("conversation_summaries.db{side}")));
    }
    fs::write(&summaries, b"corrupt").unwrap();
    assert!(!is_cli(10));
    assert!(is_cli(9) && is_cli(13));

    // Without a store of agy's there is no conversation of it, but for one the desktop says it is.
    fs::remove_dir_all(&cli).unwrap();
    assert!(!is_cli(1) && !is_cli(9) && !is_cli(12));
    assert!(is_cli(11));
}
