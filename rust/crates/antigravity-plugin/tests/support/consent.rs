use antigravity_io::{
    clock::{Clock, SystemClock},
    relay::worker::Asked,
};
use antigravity_plugin::{Model, Store};
use app_antigravity::relay::worker::{ClaimRow, Evidence};
use std::fs;

pub struct Consent {
    listing: std::collections::BTreeMap<String, String>,
    usage: app_antigravity::quota::Pools,
}
impl Consent {
    pub fn new() -> Self {
        let buckets = ["5h", "weekly"]
            .map(|w| serde_json::json!({"id":"3p-b","window":w,"remaining_fraction":0.5}));
        let raw = serde_json::json!({"command":{"data":{"groups":[{"buckets":buckets}]}}});
        Self {
            listing: app_antigravity::models::parse_models(b"gemini-x\tX\nclaude-b\tB\n").unwrap(),
            usage: app_antigravity::quota::parse_usage(raw.to_string().as_bytes()),
        }
    }
}
impl Store for Consent {
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool {
        let lock = fs::File::create("stand-in.lock").unwrap();
        lock.lock().unwrap();
        let marker = asked.text.rsplit_once('\n').unwrap().1;
        let row = ClaimRow {
            interruption_id: marker.split_once(':').unwrap().1.trim_end_matches(']'),
            marker,
            home_key: "record",
            submitting: true,
            legacy: false,
            submitted_at: Some(1700000000.25),
        };
        go(Evidence::Recovery {
            rows: &[row],
            record_home_key: "record",
            permitted: Some(true),
            unchanged: Some(true),
            same_stop: Some(true),
        });
        lock.unlock().is_ok()
    }
    fn model(&self, asked: &Asked) -> Option<Model<'_>> {
        if !asked.text.starts_with("switch") {
            return Some(Model::Ordinary);
        }
        let now = SystemClock.wall();
        Some(Model::Named {
            reserved: "claude-b",
            pick: Some("claude-b"),
            back: None,
            offer: app_antigravity::models::Offer {
                current: "gemini-x",
                blocked: app_antigravity::errors::Pool::Gemini,
                listing: &self.listing,
                listed_at: now,
                read_at: now,
                stopped_at: now - 1.,
                now,
                target: &self.usage.claude_gpt,
                minimum: 50,
                route_support: Some(true),
            },
        })
    }
}
