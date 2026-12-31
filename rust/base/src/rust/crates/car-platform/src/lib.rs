//! car-platform: the Windows layer (PLAN 1.2 row 5, seat S3.1).
//!
//! Replaces the implementation, not the behaviour, of the Python reference's `win/*`, `pwsh.py`, `shortcut.py`,
//! `startup.py` and `addremove.py`. D3: every Windows call of the core is made here, through the typed `windows`
//! crate. D15: a panic is caught where Windows calls us back (`power::WakeListener`).
//!
//! | here | the reference |
//! |---|---|
//! | `paths`, `names` | `os.path.normcase`/`realpath`, the object names of `win/sync.py` and `win/homelock.py` |
//! | `cmdline`, `spawn`, `pwsh` | `subprocess.list2cmdline`, every process started (always `CREATE_NO_WINDOW`), `pwsh.py` |
//! | `registry`, `startup`, `addremove`, `registry_reads`, `shortcut` | the registry and shortcut writers, behind a stand-in |
//! | `kernel`, `sync`, `homelock` | `win/kernel.py`, `win/sync.py`, `win/homelock.py`, `win/folderid.py` |
//! | `account` | (none: whose a process is, for `kernel`'s process list and `ipc_pipe`'s check of a pipe's server) |
//! | `engine` | (none: an engine another account could change, held from the look at its signature to its start) |
//! | `links` | `Path.is_symlink()` on Windows: the one link probe (a junction is not a link) |
//! | `localclock` | `time.localtime` and `time.mktime`: the C runtime's `_localtime64_s` and `_mktime64` |
//! | `ipc_pipe` | the advanced edition's `codex/ipc.py` pipe calls (a pipe of the caller's name; the Desktop's refused in tests) |
//! | `presence` | `notice_presence.py`'s probes (the pure `card_allowed` is car-surface's) |
//! | `realengine` | (none: the guard that keeps every test away from this PC's installed Codex, `CAR_NO_REAL_ENGINE`) |
//! | `realworld` | (none: the guards that keep a Rust-lane test from a power action, a program of ours, this PC's Credential Manager or the network, `CAR_NO_REAL_POWER`, `CAR_NO_REAL_LAUNCH`, `CAR_NO_REAL_SECRETS`, `CAR_NO_REAL_NETWORK`) |
//! | `measurehands` | the advanced edition's measurement hands (`measure.py`'s power look, wake timer, Windows build; MW's kernel calls) |
//! | `wake` | the advanced edition's `win/waketimer.py` and `win/stopflag.py` calls, behind traits a test fills |
//! | `dpapi`, `credman`, `random` | the advanced edition's `win/dpapi.py`, `credentials.py`'s Credential Manager, `secrets` (S7.2a) |
//! | `restart`, `job`, `winhttp`, `tls` | the advanced edition's Restart Manager (S7.2b), the courier's job object, HTTPS and STARTTLS (S7.3b) |
//! | `ui` (feature `ui`, off by default) | the drawing half of src/gui/*.cs: Direct2D, DirectWrite, WIC and the swap chain (v0.6.29's Rust windows) |
//! | `network`, `ownprocess`, `power`, `powerdown`, `acl`, `authenticode`, `inventory`, `typeface`, `handover` | the module of the same name in `win/` |
//!
//! Not ported: `win/dll.py` (a cache of ctypes handles and the window-class declarations the C# surfaces use: Rust
//! has no `ctypes`, and the surfaces are C#), `windows.py` (a re-export front over `codex/` and `win/`; the codex
//! half is car-codex's), and the interpreter-only half of `startup.py` (`python_launcher`, PEP 768).

mod account;
pub mod acl;
pub mod addremove;
pub mod appxstatus;
pub mod authenticode;
pub mod cmdline;
pub mod console;
pub mod credman;
pub mod dpapi;
pub mod engine;
pub mod files;
pub mod handover;
pub mod homelock;
pub mod inventory;
pub mod ipc_pipe;
pub mod job;
pub mod kernel;
pub mod languages;
pub mod links;
pub mod localclock;
pub mod measurehands;
#[cfg(feature = "soak-probe")]
pub mod memprobe;
pub mod names;
pub mod network;
pub mod ownnumbers;
pub mod ownprocess;
pub mod paths;
pub mod power;
pub mod powerdown;
pub mod presence;
#[rustfmt::skip]
mod printable_gen;
pub mod pwsh;
pub mod random;
pub mod realengine;
pub mod realworld;
pub mod registry;
pub mod registry_names;
pub mod registry_reads;
pub mod restart;
pub mod setup;
pub mod shortcut;
pub mod spawn;
pub mod startup;
pub mod sync;
pub mod tls;
pub mod typeface;
#[cfg(feature = "ui")]
pub mod ui;
pub mod wake;
#[cfg(any(feature = "ui", test))]
mod wide_name;
pub mod widepath;
pub mod win;
pub mod winhttp;
