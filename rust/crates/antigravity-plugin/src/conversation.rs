use antigravity_io::{
    clock::{Clock, SystemClock},
    data::Home,
    reader::{Desktop, words::PRODUCT},
    relay::worker::{Asked, Standing},
};
use app_antigravity::models::{Offer, Previous};
use app_contract::{
    evidence::Scope,
    ids::{ConversationId, RootId, SurfaceId},
};
use std::path::Path;

fn reader(path: &Path) -> Option<Desktop<'static>> {
    let scope = Scope {
        surface: SurfaceId::lit("desktop"),
        root: RootId::standard(PRODUCT),
    };
    Some(Desktop::new(scope, Home::open(path).ok()?, &SystemClock))
}

pub fn standing(path: &Path, asked: &Asked) -> Option<Standing> {
    Some(reader(path)?.standing(asked))
}

/// What the core reserved, after checking its policy and excluding paid use.
/// For a switch the app's own offer rules still have to agree at launch.
pub enum Model<'a> {
    Ordinary,
    Named {
        reserved: &'a str,
        offer: Offer<'a>,
        pick: Option<&'a str>,
        back: Option<Previous<'a>>,
    },
}

pub fn permitted(path: &Path, asked: &Asked, model: Model<'_>) -> Option<bool> {
    let Model::Named {
        reserved,
        mut offer,
        pick,
        back,
    } = model
    else {
        return Some(asked.model.is_none());
    };
    if asked.model.as_deref() != Some(reserved) || asked.record_claim.is_some() {
        return Some(false);
    }
    let id = ConversationId::read(PRODUCT, &asked.conversation)?;
    let current = reader(path)?.model_now(&id)?;
    offer.now = SystemClock.wall();
    Some(current == offer.current && offer.accepts(reserved, pick, back))
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_antigravity::{errors::Pool, models::parse_models, quota::parse_usage};
    use rusqlite::{Connection, params};
    use serde_json::json;
    use std::fs;

    const ID: &str = "0a1b2c3d-0001-4000-8000-000000000001";

    /// A field of a protobuf message whose number and length fit one byte or two.
    fn bytes(field: u64, raw: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for mut n in [field << 3 | 2, raw.len() as u64] {
            while n >= 128 {
                out.push(n as u8 | 128);
                n >>= 7;
            }
            out.push(n as u8);
        }
        [out, raw.to_vec()].concat()
    }
    fn stop(index: u64, model: &str) -> Vec<u8> {
        const STATUS: &[u8] = b"RESOURCE_EXHAUSTED (code 429): Individual quota reached.";
        let details = json!([{"@type": "type.googleapis.com/google.rpc.ErrorInfo",
            "reason": "QUOTA_EXHAUSTED", "domain": "cloudcode-pa.googleapis.com",
            "metadata": {"model": model, "quotaResetTimeStamp": "2026-12-20T13:00:00Z",
                "quotaResetDelay": "3600s"}}]);
        let inner = [
            bytes(1, b"Individual quota reached."),
            bytes(2, STATUS),
            bytes(6, format!("tttt-{index}").as_bytes()),
            vec![7 << 3, 0xad, 3], // 429
            bytes(9, STATUS),
            bytes(10, details.to_string().as_bytes()),
        ]
        .concat();
        let message = [bytes(3, &inner), vec![5 << 3, 1]].concat();
        [vec![1 << 3, 17, 4 << 3, 3], bytes(24, &message)].concat()
    }

    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_choice_is_held_to_the_model_that_stopped() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/scratch")
            .join(antigravity_io::nonce().unwrap());
        fs::create_dir_all(&root).unwrap();
        let folder = Folder(antigravity_io::home::resolved(&root).unwrap());
        let root = &folder.0;
        let logs = root.join("brain").join(ID).join(".system_generated/logs");
        fs::create_dir_all(&logs).unwrap();
        fs::create_dir_all(root.join("conversations")).unwrap();
        let list = Connection::open(root.join("conversation_summaries.db")).unwrap();
        list.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id TEXT PRIMARY KEY,
            parent_conversation_id TEXT, nesting_depth INTEGER, status TEXT, step_count INTEGER,
            last_user_input_step_index INTEGER, not_fully_idle INTEGER, killed INTEGER, raw_summary BLOB)",
        )
        .unwrap();
        // Idle, ended by an error.
        let listed = |steps: i64, user: i64| {
            list.execute(
                "INSERT OR REPLACE INTO conversation_summaries
                VALUES (?, '', 0, 'CASCADE_RUN_STATUS_IDLE', ?, ?, 0, 0, ?)",
                params![ID, steps, user, vec![40u8, 1, 224, 1, 1]],
            )
            .unwrap();
        };
        let steps = Connection::open(root.join(format!("conversations/{ID}.db"))).unwrap();
        steps
            .execute_batch(
                "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER,
                step_payload BLOB, metadata BLOB)",
            )
            .unwrap();
        let step = |index: i64, kind: i64, payload: Option<Vec<u8>>| {
            let at = 1_797_768_000u64 + index as u64;
            let mut time = vec![1 << 3];
            let mut n = at;
            while n >= 128 {
                time.push(n as u8 | 128);
                n >>= 7;
            }
            time.push(n as u8);
            steps
                .execute(
                    "INSERT OR REPLACE INTO steps VALUES (?, ?, 3, ?, ?)",
                    params![index, kind, payload, bytes(1, &time)],
                )
                .unwrap();
        };
        let line = |index: u64, model: Option<&str>| {
            let mut row = json!({"step_index": index, "status": "DONE", "content": "Go on.",
                "created_at": format!("2026-12-20T12:00:0{index}Z"),
                "type": "USER_INPUT", "source": "USER_EXPLICIT"});
            if let Some(model) = model {
                row["type"] = json!("PLANNER_RESPONSE");
                row["source"] = json!("MODEL");
                row["model"] = json!(model);
            }
            format!("{row}\n")
        };
        let told = |lines: &[String]| {
            fs::write(logs.join("transcript_full.jsonl"), lines.concat()).unwrap();
        };

        let listing = parse_models(b"gemini-x\tX\nclaude-b\tB\n").unwrap();
        let buckets = ["5h", "weekly"].map(|w| {
            [
                json!({"id": "3p-b", "window": w, "remaining_fraction": 0.5}),
                json!({"id": "gemini-b", "window": w, "remaining_fraction": 0.5}),
            ]
        });
        let raw = json!({"command": {"data": {"groups": [{"buckets": buckets.concat()}]}}});
        let usage = parse_usage(raw.to_string().as_bytes());
        let ask = |left: &str, chosen: &str| {
            let now = SystemClock.wall();
            let from_gemini = left.starts_with("gemini-");
            permitted(
                root,
                &Asked {
                    conversation: ID.to_owned(),
                    text: String::new(),
                    model: Some(chosen.to_owned()),
                    created_at: 0.0,
                    record_claim: None,
                },
                Model::Named {
                    reserved: chosen,
                    pick: Some(chosen),
                    back: None,
                    offer: Offer {
                        current: left,
                        blocked: if from_gemini {
                            Pool::Gemini
                        } else {
                            Pool::ClaudeGpt
                        },
                        listing: &listing,
                        listed_at: now,
                        read_at: now,
                        stopped_at: now - 1.0,
                        now,
                        target: if from_gemini {
                            &usage.claude_gpt
                        } else {
                            &usage.gemini
                        },
                        minimum: 50,
                        route_support: Some(true),
                    },
                },
            )
        };

        // The first turn stopped: no answer names a model.
        listed(2, -1);
        step(0, 14, None);
        step(1, 17, Some(stop(1, "claude-a")));
        told(&[line(0, None)]);
        assert_eq!(ask("claude-a", "gemini-x"), Some(true));
        assert_eq!(ask("claude-c", "gemini-x"), Some(false));

        // Another model answered before, and is not the one that is left.
        listed(4, 2);
        step(1, 15, None);
        step(2, 14, None);
        step(3, 17, Some(stop(3, "claude-a")));
        let before = [line(0, None), line(1, Some("gemini-y")), line(2, None)];
        told(&before);
        assert_eq!(ask("claude-a", "gemini-x"), Some(true));
        assert_eq!(ask("gemini-y", "claude-b"), Some(false));

        // The person chose another one and it answered, or it stopped as well.
        listed(6, 4);
        step(4, 14, None);
        step(5, 15, None);
        let after = [&before[..], &[line(4, None), line(5, Some("claude-c"))]].concat();
        told(&after);
        assert_eq!(ask("claude-a", "gemini-x"), Some(false));
        assert_eq!(ask("claude-c", "gemini-x"), Some(true));
        step(5, 17, Some(stop(5, "gemini-z")));
        told(&after[..4]);
        assert_eq!(ask("claude-a", "gemini-x"), Some(false));
        assert_eq!(ask("gemini-y", "claude-b"), Some(false));
        assert_eq!(ask("gemini-z", "claude-b"), Some(true));

        // Steps that cannot be read may hold such a stop.
        steps
            .execute_batch("ALTER TABLE steps RENAME COLUMN step_payload TO other")
            .unwrap();
        assert_eq!(ask("gemini-y", "claude-b"), None);
    }
}
