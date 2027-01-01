//! Where the reference reads on although a folder was moved, damaged or never made, this reads on as well.
mod app;
mod world;

use antigravity_io::data::Home;
use antigravity_io::data::git::workspace_head_digest;
use antigravity_io::reader::Desktop;
use app::*;
use app_antigravity::task::{HEAD_NONE, HEAD_UNREADABLE, head_digest};
use app_contract::error::Answer;
use app_contract::evidence::Activity;
use app_contract::ids::Time;
use app_contract::traits::{ActivityReader, ActivityRequest, Reader};
use serde_json::json;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;

/// A junction needs no right of its own, but a sandbox with low integrity may make none.
fn junction(link: &Path, to: &Path) {
    let made = std::process::Command::new("cmd")
        .creation_flags(0x0800_0000)
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(to)
        .output()
        .unwrap();
    assert!(made.status.success());
}

fn activity(app: &App) -> Activity {
    let root = app.scene.root.join("relay");
    let home = Home::open(&app.home()).unwrap();
    Desktop::new(scope(), home, &app.clock)
        .with_relay_root(root)
        .activity(&ActivityRequest {
            scope: scope(),
            since_boot: Time::new(EVENING - 1000.0).unwrap(),
            own: vec![],
        })
        .unwrap()
}

#[test]
fn a_workspace_behind_a_junction_has_its_commit() {
    let app = App::new("places-git");
    let root = &app.scene.root;
    let head = b"ref: refs/heads/main\n";
    let digest = |path: &Path| workspace_head_digest(path.to_str().unwrap());
    let repo = root.join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join(".git/HEAD"), head).unwrap();
    let want = head_digest(Some(head));
    assert_eq!(digest(&repo), want);

    junction(&root.join("moved"), &repo);
    assert_eq!(digest(&root.join("moved")), want);
    let apart = root.join("apart");
    fs::create_dir(&apart).unwrap();
    assert_eq!(digest(&apart), HEAD_NONE);
    junction(&apart.join(".git"), &repo.join(".git"));
    assert_eq!(digest(&apart), want);

    // A junction to nowhere has no `.git`, as in the reference; a file and a missing folder are no workspace.
    let gone = root.join("gone");
    fs::create_dir(&gone).unwrap();
    junction(&root.join("astray"), &gone);
    fs::remove_dir(&gone).unwrap();
    assert_eq!(digest(&root.join("astray")), HEAD_NONE);
    for path in ["repo/.git/HEAD", "gone"] {
        assert_eq!(digest(&root.join(path)), HEAD_UNREADABLE, "{path}");
    }
    for link in [root.join("moved"), apart.join(".git"), root.join("astray")] {
        fs::remove_dir(link).unwrap();
    }
}

#[test]
fn what_waits_is_counted_without_a_table_a_folder_or_a_readable_request() {
    let app = App::new("places-activity");
    let mut talk = Talk::new(1, &[(EVENING - 300.0, None)]);
    app.write(&talk);
    let waiting = |app: &App| {
        let found = activity(app);
        assert!(found.running.holds(|n| *n == 0), "{found:?}");
        match found.pending {
            Answer::Known(count) => count,
            unknown => panic!("{unknown:?}"),
        }
    };
    assert_eq!(waiting(&app), 0);

    // Requests: one that is no JSON, one too long to be one, a name that is none. The clock of this scene stands in the
    // past, so files written now are as young as can be.
    let drop = app.scene.root.join("relay/requests_bound");
    fs::write(drop.join(format!("{}.json", "a".repeat(32))), "{").unwrap();
    fs::write(
        drop.join(format!("{}.json", "b".repeat(32))),
        vec![b' '; 100_000],
    )
    .unwrap();
    fs::write(drop.join("notes.json"), "{}").unwrap();
    assert_eq!(waiting(&app), 2);

    // A conversation whose database has no table yet, and one without a database.
    talk = Talk::new(2, &[(EVENING - 300.0, None)]);
    app.write(&talk);
    app.steps(&talk.id)
        .execute_batch("DROP TABLE steps")
        .unwrap();
    assert_eq!(waiting(&app), 2);

    // The history was moved to another place and is read through the junction left behind.
    let (brain, moved) = (app.home().join("brain"), app.scene.root.join("moved"));
    fs::rename(&brain, &moved).unwrap();
    junction(&brain, &moved);
    assert_eq!(waiting(&app), 2);
    fs::remove_dir(&brain).unwrap();
}

#[test]
fn a_subagent_has_no_project_of_its_own() {
    let app = App::new("places-project");
    app.write(&Talk::stopped(1));
    let mut under = Talk::stopped(2);
    under.over = json!({"parent_conversation_id": id(1).as_str(), "nesting_depth": 1});
    app.write(&under);
    let listed = app.desktop().list(&scope()).unwrap();
    for item in &listed.items {
        let own = *item.conversation.id() == id(1);
        assert_eq!(item.project.is_some(), own);
    }
    assert_eq!(listed.items.len(), 2);
}

#[test]
fn legacy_and_remote_homes_refused_before_lookup() {
    use antigravity_io::files::Fault;
    assert_eq!(
        Home::open(Path::new(r"\\server\share\desktop")).unwrap_err(),
        Fault::Refused
    );
    for legacy in [
        r"C:\Users\Example User\.codex",
        r"C:\Users\Example User\.codex-auto-resume",
    ] {
        assert_eq!(Home::open(Path::new(legacy)).unwrap_err(), Fault::Forbidden);
    }
}
