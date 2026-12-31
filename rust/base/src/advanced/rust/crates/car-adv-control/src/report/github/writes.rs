//! The report's writes: its title and body, the base64 of its file, and publish's pull request.

use super::*;

// ------------------------------------------------------------------------------ the writes
/// `title(report, login)`.
pub fn title(report: &Value, login: &str) -> String {
    let version = match report {
        Value::Object(map) => map.get("codex_version").map(py_str).unwrap_or_default(),
        _ => String::new(),
    };
    format!("Compatibility report: {version} ({login})")
}

/// `body(product_version)`.
pub fn body(product_version: &str) -> String {
    format!(
        concat!(
            "Written by ",
            car_config::product_text!(name),
            " {product_version} (advanced edition) from my own machine's records. Counts, states and times only. It counts towards the Reported grade beside the version and nothing else."
        ),
        product_version = product_version
    )
}

/// `base64.b64encode(raw).decode("ascii")`.
pub fn base64(raw: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(raw.len().div_ceil(3) * 4);
    for chunk in raw.chunks(3) {
        let block = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(block >> 18) as usize & 63] as char);
        out.push(TABLE[(block >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(block >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[block as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// `publish(ready, raw, report, before=, runner=, sleep=)`: the writes `ready.writes()` names, in order - each one done
/// added to `ready.written` - and the pull request's address. `before()` is asked before every write and returns the
/// stop to end it; a refusal after a write leaves what was written in `ready.written`.
pub fn publish(
    ready: &mut Ready,
    raw: &[u8],
    report: &Value,
    before: &mut dyn FnMut() -> Result<(), GhError>,
    runner: &dyn Runner,
    sleep: &dyn Fn(f64),
) -> Gh<String> {
    publish_told(ready, raw, report, &mut |_written| before(), runner, sleep)
}

/// `publish` with `before` told what was written so far (`ready.written` as the reference's `before()` could read it).
/// TEST SEAM (seat proxy5e): the product's `publish` hands a `before` that does not look; the advanced proxy shows a
/// test's `Ready.written` what car-adv's holds at each ask.
pub fn publish_told(
    ready: &mut Ready,
    raw: &[u8],
    report: &Value,
    before: &mut dyn FnMut(&[Value]) -> Result<(), GhError>,
    runner: &dyn Runner,
    sleep: &dyn Fn(f64),
) -> Gh<String> {
    let github = GhSession {
        exe: ready.exe.clone(),
        cwd: ready.cwd.clone(),
        runner,
    };
    let writes = ready.writes();
    let (login, fork, branch, target) = (
        ready.login.clone(),
        ready.fork.clone(),
        ready.branch.clone(),
        ready.target.clone(),
    );
    if !ready.has_fork {
        before(&ready.written)?;
        let forked = github.api(
            "POST",
            &format!("repos/{REPOSITORY}/forks"),
            &["--jq", ".full_name"],
            None,
        )?;
        let made = GhSession::must(&forked)?;
        if made != fork {
            return Err(GhError::refused(ReportRefusal::ForkNamedOtherwise));
        }
        ready.written.push(writes[0].clone());
        // A new fork answers as a repository before GitHub has copied its git data into it, and a branch cannot be
        // made until it has: wait for its main, not for its name.
        let mut ready_at = false;
        for _attempt in 0..FORK_WAITS {
            let looked = github.api(
                "GET",
                &format!("repos/{fork}/git/ref/heads/main"),
                &["--jq", ".object.sha"],
                None,
            )?;
            if looked.0 == 0 {
                ready_at = true;
                break;
            }
            sleep(FORK_WAIT_SECONDS);
        }
        if !ready_at {
            return Err(GhError::refused(ReportRefusal::ForkNotReady));
        }
    }
    before(&ready.written)?;
    if ready.has_branch {
        let moved = github.api(
            "PATCH",
            &format!("repos/{fork}/git/refs/heads/{branch}"),
            &["-f", &format!("sha={}", ready.base), "-F", "force=true"],
            None,
        )?;
        GhSession::must(&moved)?;
    } else {
        let made = github.api(
            "POST",
            &format!("repos/{fork}/git/refs"),
            &[
                "-f",
                &format!("ref=refs/heads/{branch}"),
                "-f",
                &format!("sha={}", ready.base),
            ],
            None,
        )?;
        GhSession::must(&made)?;
    }
    ready.written.push(writes[1].clone());
    before(&ready.written)?;
    let version = match report {
        Value::Object(map) => map.get("codex_version").map(py_str).unwrap_or_default(),
        _ => String::new(),
    };
    let mut upload = Map::new();
    upload.insert(
        Str::from("message"),
        Value::from(format!("Compatibility report for {version} from {login}")),
    );
    upload.insert(Str::from("branch"), Value::from(branch.as_str()));
    upload.insert(Str::from("content"), Value::from(base64(raw)));
    let upload =
        car_machine::json::to_string(&Value::Object(upload), &car_machine::json::Options::new())
            .map_err(|_| GhError::Raised("ValueError".to_owned()))?;
    let put = github.api(
        "PUT",
        &format!("repos/{fork}/contents/{target}"),
        &["--input", "-"],
        Some(upload.as_bytes()),
    )?;
    GhSession::must(&put)?;
    ready.written.push(writes[2].clone());
    before(&ready.written)?;
    let tool_version = match report {
        Value::Object(map) => match map.get("reporter") {
            Some(Value::Object(reporter)) => {
                reporter.get("tool_version").map(py_str).unwrap_or_default()
            }
            _ => String::new(),
        },
        _ => String::new(),
    };
    let made = github.run(
        &[
            "pr",
            "create",
            "--repo",
            &format!("{HOST}/{REPOSITORY}"),
            "--base",
            "main",
            "--head",
            &format!("{login}:{branch}"),
            "--title",
            &title(report, &login),
            "--body",
            &body(&tool_version),
        ],
        None,
    )?;
    let found = if made.0 == 0 {
        pull_in(&made.1, false)
    } else {
        None
    };
    let Some(found) = found else {
        // gh refused it because one is open already, or answered without its address: what is open from this branch with
        // exactly this file is the pull request.
        let open_ones = open_reports(&github, &login)?;
        let Some(url) = sent_already(&github, &login, &branch, &target, raw, &open_ones)? else {
            return Err(GhError::refused(ReportRefusal::GhFailed));
        };
        ready.written.push(writes[3].clone());
        return Ok(url);
    };
    ready.written.push(writes[3].clone());
    Ok(found)
}
