use antigravity_io::{
    clock::Clock,
    data::Home,
    reader::{Desktop, words::PRODUCT},
};
use app_antigravity::relay::name::HomeKind;
use app_contract::{
    error::Answer,
    evidence::Scope,
    ids::{Form, SurfaceId, Time},
    spec::IdentitySpec,
    traits::{ActivityReader, ActivityRequest},
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

struct Fixed(f64);
impl Clock for Fixed {
    fn wall(&self) -> f64 {
        self.0
    }
    fn steady(&self) -> Duration {
        Duration::ZERO
    }
    fn sleep(&self, _: Duration) {}
}

fn count(value: Answer<u32>) -> Option<u32> {
    match value {
        Answer::Known(n) => Some(n),
        _ => None,
    }
}

pub fn activity(
    home: &Home,
    cli: bool,
    other: bool,
    product: Option<&Path>,
    now: f64,
) -> Option<Value> {
    let clock = Fixed(now);
    let names = IdentitySpec {
        product: PRODUCT,
        roots: &[Form::Hex(64)],
        account: None,
        receipt: None,
    };
    let kind = if cli { HomeKind::Cli } else { HomeKind::Relay };
    let key = antigravity_io::home::key(kind, home.root()).ok()?;
    let scope = Scope {
        surface: if cli {
            SurfaceId::lit("cli")
        } else {
            SurfaceId::lit("desktop")
        },
        root: names.root(&key)?,
    };
    let request = ActivityRequest {
        scope: scope.clone(),
        since_boot: Time::new(super::surface::SINCE)?,
        own: Vec::new(),
    };
    let answer = if cli {
        antigravity_cli::inspect_activity(home, &request, now)
    } else {
        let mut reader = Desktop::new(scope, home.clone(), &clock);
        if other {
            reader = reader.beside_cli_engine()
        }
        if let Some(p) = product.filter(|p| crate::devices::plain(&p.join("relay/heartbeat.json")))
        {
            reader = reader.with_relay_root(p.join("relay"));
        }
        reader.activity(&request)
    }
    .ok()?;
    Some(json!({"running":count(answer.running),"queued":count(answer.pending)}))
}
