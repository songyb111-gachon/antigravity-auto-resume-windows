//! The installation's Dashboard, opened where a run of the setup window ended with a new version: by the setup program's
//! Finish, and by the Dashboard the new one replaces.
use car_platform::{
    spawn::{Spawn, SystemStarter},
    ui::{installer, peer},
};
use std::path::Path;

pub(crate) const PROGRAM: &str = car_brand::names::SETTINGS;

fn once(
    there: bool,
    hand: impl FnOnce() -> bool,
    starting: impl FnOnce() -> bool,
    launch: impl FnOnce() -> bool,
) -> bool {
    there && (hand() || starting() || launch())
}
fn start(home: &Path, page: Option<&str>) -> Option<Spawn> {
    let mut args = vec![home.join(PROGRAM).to_str()?.to_owned()];
    args.extend(page.map(|page| format!("--page={page}")));
    Some(Spawn::new(args).with_program_quoted().with_cwd(home))
}
/// HandOver.OpenOnce: the window that is open comes forward, one still starting is left to show itself, and only where
/// there is neither is the installation's Dashboard started, on `page` where one is named. False where none will be there.
pub fn open(home: &Path, page: Option<&str>) -> bool {
    open_with(
        home,
        page,
        |name| peer::to_an_open_one(name, None, None),
        peer::runs_already,
        |start| SystemStarter.launch(start).ok().map(|child| child.id()),
        installer::allow_foreground,
    )
}
fn open_with(
    home: &Path,
    page: Option<&str>,
    hand: impl FnOnce(&str) -> bool,
    running: impl FnOnce(&str) -> bool,
    launch: impl FnOnce(&Spawn) -> Option<u32>,
    grant: impl FnOnce(u32),
) -> bool {
    let Some(start) = start(home, page) else {
        return false;
    };
    let name = &start.argv()[0];
    once(
        Path::new(name).is_file(),
        || hand(name),
        || running(name),
        || launch(&start).inspect(|pid| grant(*pid)).is_some(),
    )
}

#[test]
fn finish_and_update_grant_foreground_to_the_child_once() {
    let folder = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-g8b-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    std::fs::write(folder.path.join(PROGRAM), b"").unwrap();
    for page in [None, Some("settings")] {
        for child in [None, Some(77)] {
            let mut given = vec![];
            let mut started = 0;
            assert_eq!(
                open_with(
                    &folder.path,
                    page,
                    |_| false,
                    |_| false,
                    |spawn| {
                        started += 1;
                        assert_eq!(
                            spawn.argv().get(1),
                            page.map(|_| "--page=settings".to_owned()).as_ref()
                        );
                        child
                    },
                    |pid| given.push(pid)
                ),
                child.is_some()
            );
            assert_eq!(started, 1);
            assert_eq!(given, child.into_iter().collect::<Vec<_>>());
        }
    }
}
#[test]
fn dashboard_is_started_only_when_neither_open_nor_starting() {
    assert!(!once(false, || panic!(), || panic!(), || panic!()));
    assert!(once(true, || true, || panic!(), || panic!()));
    assert!(once(true, || false, || true, || panic!()));
    assert!(once(true, || false, || false, || true));
    assert!(!once(true, || false, || false, || false));
}
#[test]
fn the_new_dashboard_opens_on_the_page_the_old_one_stood_on() {
    let home = Path::new(r"D:\Example Folder");
    let words = |page| start(home, page).unwrap().argv()[1..].to_vec();
    assert!(words(None).is_empty());
    assert_eq!(words(Some("diagnostics")), ["--page=diagnostics"]);
    let start = start(home, None).unwrap();
    assert_eq!(
        start.argv()[0],
        home.join(car_brand::names::SETTINGS).to_str().unwrap()
    );
}
