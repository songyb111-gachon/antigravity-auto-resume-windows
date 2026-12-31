//! The gates a request to the app is written through, inside core's errand guard.

use car_machine::json::Value;
use car_policy::plug::Guards;

use crate::capabilities::Raised;
use crate::codex::ipc::{Gate, GateRaised};

/// A gate whose answer the guard already gave (the request runs inside the guard's body).
pub struct Given(pub bool);

impl Gate for Given {
    fn enter(&mut self) -> Result<Value, GateRaised> {
        Ok(Value::Bool(self.0))
    }
    fn exit(&mut self) -> Result<(), GateRaised> {
        Ok(())
    }
}

/// `launch()`: core's guard, then the launch written inside it, before the one request: a carried message's
/// (`resets.carry_message`) or the continuation's own (`launch_continuation`).
pub struct Launch<'a> {
    pub permitted: bool,
    pub write: &'a dyn Fn() -> bool,
    pub launched: bool,
}

impl Gate for Launch<'_> {
    fn enter(&mut self) -> Result<Value, GateRaised> {
        let mut permitted = self.permitted;
        if permitted {
            permitted = (self.write)();
            if permitted {
                self.launched = true;
            }
        }
        Ok(Value::Bool(permitted))
    }
    fn exit(&mut self) -> Result<(), GateRaised> {
        Ok(())
    }
}

/// `body(gate)` run inside core's guard, the guard's answer its gate; a guard that raised raises.
pub fn guarded<R>(
    guards: &mut Guards<'_>,
    body: impl FnOnce(bool) -> R,
) -> Result<Option<R>, Raised> {
    let mut body = Some(body);
    let mut out = None;
    guards(&mut |permitted| {
        if let Some(body) = body.take() {
            out = Some(body(permitted));
        }
        Value::Null
    })
    .map_err(|_| Raised::new("Exception"))?;
    Ok(out)
}
