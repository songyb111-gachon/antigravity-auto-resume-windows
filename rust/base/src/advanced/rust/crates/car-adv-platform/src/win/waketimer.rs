//! `win/waketimer.py`: a waitable timer that wakes this PC, and whether Windows allows one to (wake_for_reset, v0.6.19).
//!
//! [`WakeTimer::set`] makes one unnamed waitable timer of this process's own and sets it for an absolute time with
//! fResume; [`WakeTimer::cancel`] takes it back; [`WakeTimer::close`] closes its handle, and with it the timer.
//! [`WakeTimer::allowed`] reads the active scheme's *Allow wake timers* for the power source in use now: only 1,
//! Enable, allows it. Read, never written (F1).
//!
//! The Windows calls are car-platform's `wake` traits (D3): the product hands in `SystemTimer`/`SystemPower`, a test
//! a stand-in that records the calls. No real timer is set and no power setting read in a test.

use car_platform::wake::{
    GUID_ALLOW_RTC_WAKE, GUID_SLEEP_SUBGROUP, Handle, PowerSettings, Raised, TimerKernel,
};

pub const TIMER_ALL_ACCESS: u32 = 0x1F0003;
/// 100-nanosecond intervals from 1601-01-01 to the Unix epoch.
pub const EPOCH_AS_FILETIME: i64 = 116_444_736_000_000_000;
pub const ENABLE: u32 = 1;
/// ACLineStatus: 0 on battery, 1 on mains, 255 not known (read as mains).
pub const ON_BATTERY: u8 = 0;

/// `float(x) * 10_000_000` rounded half to even, as an exact integer taken modulo 2**64 (ctypes' `c_longlong` keeps
/// the low 64 bits of whatever Python integer it is handed). None where Python's `round` raises (inf, nan).
fn wrapped_ticks(seconds: f64) -> Option<i64> {
    let ticks = (seconds * 10_000_000.0).round_ties_even();
    if !ticks.is_finite() {
        return None;
    }
    if ticks.abs() < 9_223_372_036_854_775_808.0 {
        return Some(ticks as i64);
    }
    // |ticks| >= 2**63: an integer m * 2**e with e >= 11; its low 64 bits.
    let bits = ticks.to_bits();
    let mantissa = u128::from((bits & ((1u64 << 52) - 1)) | (1u64 << 52));
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1075;
    let low = if exponent >= 64 {
        0u64
    } else {
        (mantissa << exponent) as u64
    };
    let low = if ticks < 0.0 { low.wrapping_neg() } else { low };
    Some(low as i64)
}

/// `filetime(epoch_seconds)`: an absolute due time as SetWaitableTimer takes one, as the c_longlong it is passed in.
pub fn filetime(epoch_seconds: f64) -> Option<i64> {
    wrapped_ticks(epoch_seconds).map(|ticks| ticks.wrapping_add(EPOCH_AS_FILETIME))
}

/// `filetime(epoch_seconds)` as the reference's function answers it, a Python integer of any size, in decimal digits:
/// the epoch's FILETIME plus `int(round(seconds * 10_000_000))` (test seam, seat proxy5g: the advanced proxy hands a
/// test the function's own value; the timer itself passes [`filetime`], the c_longlong). `round` of an infinity raises
/// OverflowError, of a NaN ValueError.
pub fn filetime_exact(epoch_seconds: f64) -> Result<String, &'static str> {
    let ticks = (epoch_seconds * 10_000_000.0).round_ties_even();
    if ticks.is_nan() {
        return Err("ValueError");
    }
    if ticks.is_infinite() {
        return Err("OverflowError");
    }
    if ticks.abs() < 1e30 {
        // exact in an i128: below 2**100, and an integer-valued double
        return Ok((ticks as i128 + i128::from(EPOCH_AS_FILETIME)).to_string());
    }
    // |ticks| >= 1e30: m * 2**e exactly (e > 0), in decimal digits; the epoch's few digits cannot change its sign.
    let bits = ticks.to_bits();
    let mantissa = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1075;
    // little-endian base-10**9 limbs
    let mut limbs: Vec<u64> = vec![mantissa % 1_000_000_000, mantissa / 1_000_000_000];
    for _ in 0..exponent {
        let mut carry = 0u64;
        for limb in &mut limbs {
            let doubled = *limb * 2 + carry;
            *limb = doubled % 1_000_000_000;
            carry = doubled / 1_000_000_000;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    // the epoch added (ticks > 0) or taken away from the magnitude (ticks < 0)
    let epoch = EPOCH_AS_FILETIME as u64;
    let epoch_limbs = [
        epoch % 1_000_000_000,
        (epoch / 1_000_000_000) % 1_000_000_000,
        epoch / 1_000_000_000_000_000_000,
    ];
    if ticks > 0.0 {
        let mut carry = 0u64;
        for (index, limb) in limbs.iter_mut().enumerate() {
            let sum = *limb + epoch_limbs.get(index).copied().unwrap_or(0) + carry;
            *limb = sum % 1_000_000_000;
            carry = sum / 1_000_000_000;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    } else {
        let mut borrow = 0u64;
        for (index, limb) in limbs.iter_mut().enumerate() {
            let take = epoch_limbs.get(index).copied().unwrap_or(0) + borrow;
            if *limb >= take {
                *limb -= take;
                borrow = 0;
            } else {
                *limb = *limb + 1_000_000_000 - take;
                borrow = 1;
            }
        }
    }
    while limbs.len() > 1 && limbs.last() == Some(&0) {
        limbs.pop();
    }
    let mut digits = if ticks < 0.0 {
        String::from("-")
    } else {
        String::new()
    };
    let mut parts = limbs.iter().rev();
    if let Some(first) = parts.next() {
        digits.push_str(&first.to_string());
    }
    for limb in parts {
        digits.push_str(&format!("{limb:09}"));
    }
    Ok(digits)
}

/// One waitable timer of this process's own, set to wake the PC, and the question whether Windows allows it.
pub struct WakeTimer {
    kernel: Box<dyn TimerKernel>,
    power: Box<dyn PowerSettings>,
    handle: Option<Handle>,
    /// The time it is set for, in Unix seconds, or None.
    pub due: Option<f64>,
}

impl WakeTimer {
    pub fn new(kernel: Box<dyn TimerKernel>, power: Box<dyn PowerSettings>) -> WakeTimer {
        WakeTimer {
            kernel,
            power,
            handle: None,
            due: None,
        }
    }

    /// `on_battery()`: what `GetSystemPowerStatus` says, False where it fails. A raise is the caller's.
    pub fn on_battery(&mut self) -> Result<bool, Raised> {
        Ok(self.kernel.system_power_status()? == Some(ON_BATTERY))
    }

    /// Whether Windows' Allow wake timers is Enable for the power source in use now. Anything that cannot be read is
    /// not allowed.
    pub fn allowed(&mut self) -> bool {
        self.read_allowed().unwrap_or(false)
    }

    fn read_allowed(&mut self) -> Result<bool, Raised> {
        let battery = self.on_battery()?;
        let (code, scheme) = self.power.active_scheme()?;
        let Some(scheme) = scheme else {
            return Ok(false);
        };
        if code != 0 {
            // The audit's F11 (seat fixb): a scheme Windows handed back with a failing code is freed too - the
            // reference returned before its `LocalFree`, and the scheme leaked.
            self.kernel.local_free(&scheme)?;
            return Ok(false);
        }
        // The scheme is freed whatever the read did (the reference's `finally`).
        let read =
            self.power
                .read_value_index(battery, &scheme, GUID_SLEEP_SUBGROUP, GUID_ALLOW_RTC_WAKE);
        self.kernel.local_free(&scheme)?;
        let (found, value) = read?;
        Ok(found == 0 && value == ENABLE)
    }

    /// The timer set, or moved, to wake the PC at `epoch_seconds`. Whether Windows took it.
    pub fn set(&mut self, epoch_seconds: f64) -> bool {
        if self.arm(epoch_seconds) != Ok(true) {
            return false;
        }
        self.due = Some(epoch_seconds);
        true
    }

    fn arm(&mut self, epoch_seconds: f64) -> Result<bool, Raised> {
        let handle = match self.handle {
            Some(handle) => handle,
            None => {
                let made = self.kernel.create_waitable_timer(TIMER_ALL_ACCESS)?;
                self.handle = (made != 0).then_some(made);
                match self.handle {
                    Some(handle) => handle,
                    None => return Ok(false),
                }
            }
        };
        let due = filetime(epoch_seconds).ok_or(Raised)?;
        self.kernel.set_waitable_timer(handle, due, 0, true)
    }

    /// The timer taken back, where one is set. Whether one was.
    pub fn cancel(&mut self) -> bool {
        if self.due.is_none() {
            return false;
        }
        if let Some(handle) = self.handle {
            let _ = self.kernel.cancel_waitable_timer(handle);
        }
        self.due = None;
        true
    }

    /// Its handle closed, and with it the timer, as when this process ends.
    pub fn close(&mut self) {
        if let Some(handle) = self.handle {
            let _ = self.kernel.close_handle(handle);
        }
        self.handle = None;
        self.due = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_platform::wake::Scheme;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Kernel(Arc<AtomicUsize>);

    impl TimerKernel for Kernel {
        fn create_waitable_timer(&mut self, _access: u32) -> Result<Handle, Raised> {
            Ok(0)
        }
        fn set_waitable_timer(
            &mut self,
            _: Handle,
            _: i64,
            _: i32,
            _: bool,
        ) -> Result<bool, Raised> {
            Ok(false)
        }
        fn cancel_waitable_timer(&mut self, _: Handle) -> Result<bool, Raised> {
            Ok(false)
        }
        fn close_handle(&mut self, _: Handle) -> Result<bool, Raised> {
            Ok(true)
        }
        fn system_power_status(&mut self) -> Result<Option<u8>, Raised> {
            Ok(Some(1))
        }
        fn local_free(&mut self, _scheme: &Scheme) -> Result<(), Raised> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    struct Power(u32);

    impl PowerSettings for Power {
        fn active_scheme(&mut self) -> Result<(u32, Option<Scheme>), Raised> {
            Ok((
                self.0,
                Some(Scheme {
                    pointer: 0x1000,
                    guid: 7,
                }),
            ))
        }
        fn read_value_index(
            &mut self,
            _: bool,
            _: &Scheme,
            _: u128,
            _: u128,
        ) -> Result<(u32, u32), Raised> {
            Ok((0, ENABLE))
        }
    }

    /// The audit's F11 (seat fixb): a scheme handed back with a failing code is freed once, as a good one is.
    #[test]
    fn a_scheme_with_a_failing_code_is_freed() {
        for (code, allowed) in [(0, true), (2, false)] {
            let freed = Arc::new(AtomicUsize::new(0));
            let mut timer =
                WakeTimer::new(Box::new(Kernel(Arc::clone(&freed))), Box::new(Power(code)));
            assert_eq!(timer.allowed(), allowed, "code {code}");
            assert_eq!(freed.load(Ordering::SeqCst), 1, "code {code}: freed once");
        }
    }

    #[test]
    fn filetime_exact_is_python_s_integer() {
        use super::filetime_exact;
        assert_eq!(filetime_exact(0.0).as_deref(), Ok("116444736000000000"));
        assert_eq!(filetime_exact(1.5).as_deref(), Ok("116444736015000000"));
        assert_eq!(filetime_exact(-1.0).as_deref(), Ok("116444735990000000"));
        assert_eq!(
            filetime_exact(1e20).as_deref(),
            Ok("1000000000116444749287555072")
        );
        assert_eq!(filetime_exact(f64::INFINITY), Err("OverflowError"));
        assert_eq!(filetime_exact(f64::NAN), Err("ValueError"));
        // 2**80 seconds: the double nearest 2**80 * 1e7, exactly, plus the epoch (Python's own integers)
        assert_eq!(
            filetime_exact(2f64.powi(80)).as_deref(),
            Ok("12089258196146408191797760000000")
        );
        assert_eq!(
            filetime_exact(-(2f64.powi(80))).as_deref(),
            Ok("-12089258196146175302325760000000")
        );
    }

    #[test]
    fn filetime_rounds_half_to_even_and_wraps_as_c_longlong() {
        assert_eq!(filetime(0.0), Some(116_444_736_000_000_000));
        assert_eq!(filetime(1.5), Some(116_444_736_015_000_000));
        assert_eq!(filetime(f64::INFINITY), None);
        assert_eq!(filetime(f64::NAN), None);
        // 2**80 seconds: 2**80 * 1e7 = 78125 * 2**87, whose low 64 bits are 0; ctypes keeps the epoch alone.
        assert_eq!(filetime(2f64.powi(80)), Some(116_444_736_000_000_000));
    }
}
