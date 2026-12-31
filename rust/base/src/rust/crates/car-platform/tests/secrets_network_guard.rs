//! Seat guardfix (REVIEW-gate2 FIX 3): where `CAR_NO_REAL_SECRETS` / `CAR_NO_REAL_NETWORK` name a file,
//! `credman::Windows` reads, writes and deletes nothing and `winhttp::send` reaches nothing beyond 127.0.0.1; each
//! refusal is appended to the file. One test in a file of its own: the variables are this process's.
//!
//! Never reaches this PC's Credential Manager or the network, even with a guard broken: the Credential Manager is
//! asked only for a target outside its prefix (refused by the prefix's own look where the guard is gone - the record is
//! what tells the two apart), and the network only for a plain-HTTP address beyond 127.0.0.1 (refused by WinHTTP's own
//! rule before anything is asked, likewise).

use car_platform::credman::{Backend, CredError, Windows};
use car_platform::realworld::{NO_REAL_NETWORK, NO_REAL_SECRETS, SECRETS_REFUSED};
use car_platform::winhttp::{Asked, Error, send};

#[test]
fn a_secret_and_the_network_are_refused_and_recorded() {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-guardfix-secrets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let secrets = folder.join("secrets.txt");
    let network = folder.join("network.txt");
    // SAFETY: this file's one test, before anything else runs; nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var(NO_REAL_SECRETS, &secrets);
        std::env::set_var(NO_REAL_NETWORK, &network);
    }

    // The Credential Manager: a target outside the prefix, so a broken guard still writes nothing.
    let store = Windows {
        prefix: "CodexAutoResume/guardfix-never-a-target/",
    };
    let target = "NotOurs/guardfix/telegram";
    let refused = CredError(SECRETS_REFUSED);
    assert_eq!(store.read(target), Err(refused));
    assert_eq!(store.write(target, "not-a-secret"), Err(refused));
    assert_eq!(store.delete(target), Err(refused));
    assert_eq!(
        std::fs::read_to_string(&secrets).unwrap_or_default(),
        format!("secret\tread\t{target}\nsecret\twrite\t{target}\nsecret\tdelete\t{target}\n"),
        "the refusals recorded, never the secret"
    );

    // The network: plain HTTP beyond 127.0.0.1, which WinHTTP's own rule refuses too; only the scheme and host are kept.
    let asked = Asked {
        url: "http://example.invalid/bot123456:token/getMe?offset=1",
        method: "POST",
        headers: &[],
        body: Some(b"{}"),
        timeout_ms: 1000,
        whole_ms: 1000,
        most: 16,
        secure: false,
    };
    assert_eq!(send(&asked).err(), Some(Error::Refused));
    let said = std::fs::read_to_string(&network).unwrap_or_default();
    assert_eq!(said, "network\tPOST http://example.invalid\n");
    assert!(!said.contains("token"), "a path's token was recorded");

    // A test's own loopback server is not the network: 127.0.0.1 goes on to WinHTTP (port 9 of this PC answers nothing
    // or refuses), and nothing is recorded.
    let local = Asked {
        url: "http://127.0.0.1:9/",
        method: "GET",
        headers: &[],
        body: None,
        timeout_ms: 500,
        whole_ms: 500,
        most: 16,
        secure: false,
    };
    let _ = send(&local);
    assert_eq!(std::fs::read_to_string(&network).unwrap_or_default(), said);

    // A variable that names no absolute file refuses all the same, recording nothing.
    // SAFETY: as above.
    unsafe { std::env::set_var(NO_REAL_SECRETS, "1") };
    assert_eq!(store.read(target), Err(refused));
    assert_eq!(
        std::fs::read_to_string(&secrets)
            .unwrap_or_default()
            .lines()
            .count(),
        3
    );
    let _ = std::fs::remove_dir_all(&folder);
}
