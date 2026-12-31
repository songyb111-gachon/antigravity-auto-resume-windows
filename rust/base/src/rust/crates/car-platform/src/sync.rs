//! The named objects the watcher is one of, and the three it is woken by (`win/sync.py`).
//!
//! One mutex says a watcher is running; a manual-reset event asks it to stop and an auto-reset event asks it to
//! look now; and one more asks its icon to show a demo card. Each is created at this process's own integrity level
//! and refused if something lower got there first (`kernel::refuse_if_squatted`), because a named object is a name
//! anyone in the session can take. The names are `names`'s: the same as the Python reference makes, so a Rust
//! process and a Python process of one home see one watcher.

use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{SYNCHRONIZATION_SYNCHRONIZE, WaitForMultipleObjects};

use crate::kernel::{Squatted, refuse_if_squatted};
use crate::names;
use crate::paths::{path_home_identity, wide};
use crate::win::{self, Handle};
use car_machine::domain::errors::AdapterError;

const EVENT_MODIFY_STATE: u32 = 0x0002;

/// Keep the refusal and drop any handle returned with it.
fn refused(squatted: Squatted) -> AdapterError {
    squatted.error
}

fn millis(seconds: f64) -> u32 {
    (seconds.clamp(0.0, 3600.0) * 1000.0) as u32
}

#[test]
fn unreadable_labels_leave_no_named_handles_open() {
    for index in 0..64 {
        let name = format!("car-hunt-label-{}-{index}", std::process::id());
        let (made, existed) = win::create_event(true, false, Some(&wide(&name)));
        assert!(!existed);
        let error = refused(Squatted {
            error: AdapterError("object_label_unreadable"),
            open: Handle::new(made.unwrap()),
        });
        assert_eq!(error.0, "object_label_unreadable");
        assert!(!signal_named(&name), "handle {index} stayed open");
    }
}

/// The home every object name is made from (`os.path.normcase(str(Path.home().resolve()))`, read by each constructor of
/// win/sync.py): where no home can be told Python's `Path.home()` raises RuntimeError - not an AdapterError, so no
/// `except AdapterError` of a caller takes it - and so does this ([`crate::paths::raise_no_home`]).
fn home() -> Result<String, AdapterError> {
    Ok(path_home_identity())
}

/// Current-session named mutex, default user DACL, unique per user + state path. Abandonment grants the lock; the
/// engine must reconcile its durable dispatch journal before sending. No PID-file inference or force-unlocking.
pub struct Mutex {
    pub name: String,
    timeout: f64,
    handle: Option<Handle>,
    pub abandoned: bool,
}

impl Mutex {
    /// `Mutex(name, timeout)`; the timeout is clamped to 0..60 seconds.
    pub fn new(name: &str, timeout: f64) -> Result<Self, AdapterError> {
        Ok(Self::for_home(&home()?, name, timeout))
    }

    pub fn for_home(home: &str, name: &str, timeout: f64) -> Self {
        Mutex {
            name: names::mutex_name_for(home, name),
            timeout: timeout.clamp(0.0, 60.0),
            handle: None,
            abandoned: false,
        }
    }

    pub fn held(&self) -> bool {
        self.handle.is_some()
    }

    /// `__enter__`: create the mutex, refuse it if squatted, and wait for it up to the timeout.
    pub fn enter(&mut self) -> Result<(), AdapterError> {
        let name = wide(&self.name);
        let (created, existed) = win::create_mutex(&name);
        let handle = created
            .ok()
            .and_then(Handle::new)
            .ok_or(AdapterError("mutex_creation_failed"))?;
        let handle = refuse_if_squatted(handle, existed).map_err(refused)?;
        let result = win::wait(handle.raw(), (self.timeout * 1000.0) as u32);
        if result != WAIT_OBJECT_0 && result != WAIT_ABANDONED {
            drop(handle);
            return Err(AdapterError(if result == WAIT_TIMEOUT {
                "mutex_busy"
            } else {
                "mutex_wait_failed"
            }));
        }
        self.abandoned = result == WAIT_ABANDONED;
        self.handle = Some(handle);
        Ok(())
    }

    /// `__exit__`.
    pub fn exit(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = win::release_mutex(handle.raw());
        }
    }
}

impl Drop for Mutex {
    fn drop(&mut self) {
        self.exit();
    }
}

/// `watcher_running()`'s probe (`with Mutex(state_dir, timeout=0.0): return False`; `mutex_busy` is True; any other
/// failure None), made on a thread of its own. A Windows mutex is recursive on the thread that owns it, so the same
/// probe made on the watcher's own thread - the Rust core reads the popup's status in the watch loop, where the
/// reference read it on the popup's worker thread - took the watcher's mutex again and answered "not running" while
/// it ran (seat popfix, 2026-12-04: the installed alpha's popup said "needs your attention" with a grey light).
pub fn held_elsewhere(name: &str) -> Option<bool> {
    let name = name.to_owned();
    let asked = std::thread::Builder::new()
        .name("car-mutex-probe".into())
        .spawn(move || {
            let mut mutex = Mutex::new(&name, 0.0).ok()?;
            match mutex.enter() {
                Ok(()) => {
                    mutex.exit();
                    Some(false)
                }
                Err(error) if error.0 == "mutex_busy" => Some(true),
                Err(_) => None,
            }
        })
        .ok()?;
    // What the probe raised (no home to name the mutex from) is raised here, as the probe made in place raised it.
    match asked.join() {
        Ok(found) => found,
        Err(raised) => std::panic::resume_unwind(raised),
    }
}

/// `SetEvent` on an event opened for modify only: false when no watcher currently holds it.
fn signal_named(name: &str) -> bool {
    let wide_name = wide(name);
    let Some(handle) = win::open_event(EVENT_MODIFY_STATE, false, &wide_name)
        .ok()
        .and_then(Handle::new)
    else {
        return false;
    };
    win::set_event(handle.raw()).is_ok()
}

fn create_event(
    name: &str,
    manual_reset: bool,
    failure: &'static str,
) -> Result<(Handle, bool), AdapterError> {
    let wide_name = wide(name);
    let (created, existed) = win::create_event(manual_reset, false, Some(&wide_name));
    let handle = created
        .ok()
        .and_then(Handle::new)
        .ok_or(AdapterError(failure))?;
    Ok((
        refuse_if_squatted(handle, existed).map_err(refused)?,
        existed,
    ))
}

/// WindowReopen's passive listener shares the kernel owner and integrity
/// checks. Opening an existing event must never reset an installer's signal.
pub struct UpdateNotice(Handle);
impl UpdateNotice {
    pub fn listen(name: &str) -> Option<Self> {
        let (made, existed) = win::create_event(true, false, Some(&wide(name)));
        let handle = Handle::new(made.ok()?)?;
        refuse_if_squatted(handle, existed).ok().map(Self)
    }
    pub fn raised(&self) -> bool {
        win::wait(self.0.raw(), 0) == WAIT_OBJECT_0
    }
    pub fn install_running() -> bool {
        Self::running_at(&KeptMutex::new(names::INSTALL_LOCK))
    }
    fn running_at(gate: &KeptMutex) -> bool {
        let Ok(handle) = gate.handle() else {
            return false;
        };
        match win::wait(handle, 0) {
            WAIT_TIMEOUT => true,
            WAIT_ABANDONED | WAIT_OBJECT_0 => {
                gate.give();
                false
            }
            _ => false,
        }
    }
}

/// Manual-reset named event so `stop` can wake the watcher without killing it.
pub struct StopEvent {
    pub name: String,
    handle: Option<Handle>,
}

impl StopEvent {
    pub fn new(name: &str) -> Result<Self, AdapterError> {
        Ok(Self::for_home(&home()?, name))
    }

    pub fn for_home(home: &str, name: &str) -> Self {
        StopEvent {
            name: names::stop_name_for(home, name),
            handle: None,
        }
    }

    pub fn raw(&self) -> Option<HANDLE> {
        self.handle.as_ref().map(Handle::raw)
    }

    pub fn enter(&mut self) -> Result<(), AdapterError> {
        let (handle, existed) = create_event(&self.name, true, "stop_event_creation_failed")?;
        self.attach(handle, existed);
        Ok(())
    }

    fn attach(&mut self, handle: Handle, existed: bool) {
        // A fresh event is born clear and already reachable by another process.
        if existed {
            let _ = win::reset_event(handle.raw());
        }
        self.handle = Some(handle);
    }

    /// True when a stop was requested; false after the timeout elapsed.
    pub fn wait(&self, seconds: f64) -> bool {
        self.handle
            .as_ref()
            .is_some_and(|handle| win::wait(handle.raw(), millis(seconds)) == WAIT_OBJECT_0)
    }

    pub fn exit(&mut self) {
        self.handle = None;
    }

    /// Signal a running watcher. False when no watcher currently holds the event.
    pub fn signal(&self) -> bool {
        signal_named(&self.name)
    }
}

impl Drop for StopEvent {
    fn drop(&mut self) {
        self.exit();
    }
}

#[test]
fn a_stop_signalled_by_name_during_creation_survives_entry() {
    let state = format!("car-hunt-stop-{}", std::process::id());
    let mut listener = StopEvent::for_home("ExampleUser", &state);
    let client = StopEvent::for_home("ExampleUser", &state);
    let (handle, existed) =
        create_event(&listener.name, true, "stop_event_creation_failed").unwrap();
    assert!(!existed);
    assert!(client.signal());
    listener.attach(handle, existed);
    assert!(listener.wait(0.0));
    assert!(listener.wait(0.0));
    let stale = listener.handle.take().unwrap();
    listener.attach(stale, true);
    assert!(!listener.wait(0.0));
}

/// Auto-reset named event: "look now", sent by Retry Now. Only the watcher creates it; a client can only open it
/// and set it. It is never an instruction to send: a wake runs the ordinary tick, every gate included.
pub struct WakeEvent {
    pub name: String,
    handle: Option<Handle>,
}

impl WakeEvent {
    pub fn new(name: &str) -> Result<Self, AdapterError> {
        Ok(Self::for_home(&home()?, name))
    }

    pub fn for_home(home: &str, name: &str) -> Self {
        WakeEvent {
            name: names::wake_name_for(home, name),
            handle: None,
        }
    }

    pub fn raw(&self) -> Option<HANDLE> {
        self.handle.as_ref().map(Handle::raw)
    }

    pub fn enter(&mut self) -> Result<(), AdapterError> {
        let (handle, _) = create_event(&self.name, false, "wake_event_creation_failed")?;
        self.handle = Some(handle);
        Ok(())
    }

    pub fn exit(&mut self) {
        self.handle = None;
    }

    /// Ask a running watcher to look now. False when none holds the event.
    pub fn signal(&self) -> bool {
        signal_named(&self.name)
    }
}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        self.exit();
    }
}

/// Auto-reset named event: "show me what happens", sent from Diagnostics. It reaches no store and no engine: all a
/// signal can ever do is draw one card of made-up words.
pub struct DemoEvent {
    pub name: String,
    handle: Option<Handle>,
}

impl DemoEvent {
    pub fn new(name: &str) -> Result<Self, AdapterError> {
        Ok(Self::for_home(&home()?, name))
    }

    pub fn for_home(home: &str, name: &str) -> Self {
        DemoEvent {
            name: names::demo_name_for(home, name),
            handle: None,
        }
    }

    pub fn enter(&mut self) -> Result<(), AdapterError> {
        let (handle, _) = create_event(&self.name, false, "wake_event_creation_failed")?;
        self.handle = Some(handle);
        Ok(())
    }

    pub fn exit(&mut self) {
        self.handle = None;
    }

    pub fn signal(&self) -> bool {
        signal_named(&self.name)
    }

    /// Whether it was signalled since the last look, which resets it. Never waits.
    pub fn taken(&self) -> bool {
        self.handle
            .as_ref()
            .is_some_and(|handle| win::wait(handle.raw(), 0) == WAIT_OBJECT_0)
    }
}

impl Drop for DemoEvent {
    fn drop(&mut self) {
        self.exit();
    }
}

/// Wait on several events. The index of the one signalled, or None on timeout (or when none is given: the time is
/// slept out, as the reference does).
pub fn wait_any(handles: &[Option<HANDLE>], seconds: f64) -> Option<usize> {
    let live: Vec<HANDLE> = handles.iter().flatten().copied().collect();
    if live.is_empty() {
        std::thread::sleep(Duration::from_millis(u64::from(millis(seconds))));
        return None;
    }
    // SAFETY: handles the caller owns, in a slice that outlives the call.
    let result = unsafe { WaitForMultipleObjects(&live, false, millis(seconds)) };
    let index = result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    if index < live.len() {
        return handles
            .iter()
            .position(|handle| *handle == Some(live[index]));
    }
    None
}

#[allow(dead_code)]
const _SYNCHRONIZE: u32 = SYNCHRONIZATION_SYNCHRONIZE.0;

/// A named mutex whose handle is opened once and kept for the life of the process, taken without waiting
/// (`report/flow.ReportMutex`): when another process dies holding it the object outlives it, and the next take here is
/// told it was abandoned. Refused (as busy) where a lower-integrity process made it first.
#[derive(Debug)]
pub struct KeptMutex {
    name: String,
    handle: std::sync::Mutex<Option<Handle>>,
}

/// Another holds it now, or it could not be had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Busy;

impl KeptMutex {
    /// The mutex of this exact object name (`names::mutex_name_for`'s).
    pub fn new(name: &str) -> KeptMutex {
        KeptMutex {
            name: name.to_owned(),
            handle: std::sync::Mutex::new(None),
        }
    }

    /// The kept handle, opened on first use. A squatted object is closed (the reference then closes its value a
    /// second time, which can only fail or close an unrelated handle: seat R2 closes it once); one whose label could
    /// not be read is closed, as the reference closes it.
    fn handle(&self) -> Result<HANDLE, Busy> {
        let mut held = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(handle) = held.as_ref() {
            return Ok(handle.raw());
        }
        let name = wide(&self.name);
        let (created, existed) = win::create_mutex(&name);
        let handle = created.ok().and_then(Handle::new).ok_or(Busy)?;
        let handle = refuse_if_squatted(handle, existed).map_err(|_| Busy)?;
        let raw = handle.raw();
        *held = Some(handle);
        Ok(raw)
    }

    /// `take()`: taken on the calling thread without waiting; whether the holder before let it go by dying.
    pub fn take(&self) -> Result<bool, Busy> {
        let handle = self.handle()?;
        let result = win::wait(handle, 0);
        if result != WAIT_OBJECT_0 && result != WAIT_ABANDONED {
            return Err(Busy);
        }
        Ok(result == WAIT_ABANDONED)
    }

    /// `give()`: let go, on the thread that took it; the handle stays open.
    pub fn give(&self) {
        let held = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(handle) = held.as_ref() {
            // A release by a thread that does not hold it only fails.
            let _ = win::release_mutex(handle.raw());
        }
    }
}

#[cfg(test)]
mod kept_tests {
    use super::*;

    #[test]
    fn only_a_live_other_owner_can_dismiss_finish() {
        let name = format!("car-v0629-g8b-install-{}", std::process::id());
        let gate = KeptMutex::new(&name);
        let running = || UpdateNotice::running_at(&gate);
        assert!(!running());
        for abandon in [false, true] {
            let barrier = std::sync::Barrier::new(2);
            std::thread::scope(|scope| {
                let owner = scope.spawn(|| {
                    let got = gate.take();
                    barrier.wait();
                    barrier.wait();
                    assert_eq!(got, Ok(false));
                    if !abandon {
                        gate.give()
                    }
                });
                barrier.wait();
                let held = running();
                barrier.wait();
                owner.join().unwrap();
                assert!(held);
            });
            assert!(!running());
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    assert_eq!(gate.take(), Ok(false));
                    gate.give();
                });
            });
        }
    }
    #[test]
    fn a_kept_mutex_is_taken_without_waiting_and_busy_for_another_thread() {
        let name = format!("car-platform-kept-test-{}", std::process::id());
        let kept = std::sync::Arc::new(KeptMutex::new(&name));
        assert_eq!(kept.take(), Ok(false));
        let other = std::sync::Arc::clone(&kept);
        assert_eq!(
            std::thread::spawn(move || other.take()).join().unwrap(),
            Err(Busy)
        );
        kept.give();
        let other = std::sync::Arc::clone(&kept);
        let taken = std::thread::spawn(move || {
            let found = other.take();
            other.give();
            found
        });
        assert_eq!(taken.join().unwrap(), Ok(false));
    }
}
