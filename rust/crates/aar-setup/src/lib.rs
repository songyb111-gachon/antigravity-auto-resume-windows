//! The four private commands used by the installation transaction.
#![forbid(unsafe_code)]

use antigravity_plugin::{
    holders::{self, Kind},
    payload::{self, Edition, PLUGIN_NAME},
};
use car_bin::{
    Role,
    cli::{Io, Machine},
};
use plug_inst::{Cause, Payload, Product, Review, Site, plain_file, version};
use serde_json::Value;
use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(test)]
mod tests;

type Answer<T> = Result<T, &'static str>;
const SIDE: &str = r"sidecars\relay\sidecar.json";

pub fn roles() -> &'static [Role] {
    &[
        Role {
            word: "plugin-check",
            run: |m, a, o, _| run(m, "check", a, o),
        },
        Role {
            word: "plugin-publish",
            run: |m, a, o, _| run(m, "publish", a, o),
        },
        Role {
            word: "plugin-restore",
            run: |m, a, o, _| run(m, "restore", a, o),
        },
        Role {
            word: "plugin-remove",
            run: |m, a, o, _| run(m, "remove", a, o),
        },
    ]
}

fn run(machine: &Machine, action: &str, args: &[String], io: &mut Io) -> i32 {
    let answer = request(machine, action, args);
    match answer {
        Ok(word) => {
            io.say(word);
            0
        }
        Err(word) => {
            io.say(word);
            if word == "usage" { 2 } else { 1 }
        }
    }
}

#[derive(Clone, Copy)]
enum Task<'a> {
    Check(Option<Edition>, bool),
    Publish(Edition, bool, &'a str),
    Restore(&'a str),
    Remove,
}

fn parse<'a>(action: &str, args: &'a [String]) -> Answer<Task<'a>> {
    let id = |value: &String| value.len() == 32 && value.bytes().all(|c| c.is_ascii_hexdigit());
    let edition = |word: &String| match word.as_str() {
        "standard" => Ok(Edition::Standard),
        "advanced" => Ok(Edition::Advanced),
        _ => Err("usage"),
    };
    let change = |word: &String| match word.as_str() {
        "same" => Ok(false),
        "change" => Ok(true),
        _ => Err("usage"),
    };
    match (action, args) {
        ("check", [mode]) if mode == "remove" => Ok(Task::Check(None, false)),
        ("check", [to, allow]) => Ok(Task::Check(Some(edition(to)?), change(allow)?)),
        ("publish", [to, allow, key]) if id(key) => {
            Ok(Task::Publish(edition(to)?, change(allow)?, key))
        }
        ("restore", [key]) if id(key) => Ok(Task::Restore(key)),
        ("remove", []) => Ok(Task::Remove),
        _ => Err("usage"),
    }
}

fn request(machine: &Machine, action: &str, args: &[String]) -> Answer<&'static str> {
    let Some((root, words)) = args.split_first() else {
        return Err("usage");
    };
    let task = parse(action, words)?;
    // Resolve again in this process. A command line cannot name a different
    // home or supply a plugin location or a program for us to publish.
    let configured = car_bin::setup::runtime_home(machine).map_err(|_| "home")?;
    let paths = machine.paths(Some(&configured)).map_err(|_| "home")?;
    if !paths.home.eq_ignore_ascii_case(root) || paths.owns_home() != Ok(true) {
        return Err("home");
    }
    let home = Path::new(&paths.home);
    let data = PathBuf::from(machine.host.codex_home());
    let site = site(home, &data)?;
    // The same signed running or default copy as setup-answers, including
    // on the direct Install.cmd route. Uninstall needs no desktop app.
    let word = execute(
        &site,
        home,
        Path::new(&machine.project_root),
        task,
        || machine.outside.setup_finds_app(),
        || {
            quiet(
                || {
                    holders::holders(home, &site.target()).map(|list| {
                        list.into_iter()
                            .filter(|h| h.blocks_plugin())
                            .map(|h| h.kind)
                            .collect()
                    })
                },
                std::thread::sleep,
            )
        },
    )?;
    if matches!(task, Task::Remove) && word != "skipped" {
        antigravity_plugin::remove::clean_sidecar_data(&data);
    }
    Ok(word)
}

fn site(home: &Path, data: &Path) -> Answer<Site> {
    let parent = data.parent().ok_or("store")?.join(r"config\plugins");
    let upper = |p: &Path| {
        p.to_str()
            .map(|v| PathBuf::from(v.to_uppercase()))
            .ok_or("store")
    };
    if data.file_name().is_none()
        || data
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || !data.is_absolute()
        || !home.is_absolute()
        || upper(&parent)?.starts_with(upper(home)?)
        || upper(home)?.starts_with(upper(&parent)?)
    {
        return Err("store");
    }
    Ok(Site {
        product: Product::Antigravity,
        parent,
        state: home.join("plugin-history"),
        settings: None,
    })
}

fn quiet(
    mut ask: impl FnMut() -> Option<Vec<Kind>>,
    mut sleep: impl FnMut(Duration),
) -> Answer<()> {
    for attempt in 0..=12 {
        if let Some(held) = ask() {
            // The installer closes its own Dashboard and hands over its
            // watcher after this check. Only plugin holders block it here.
            if held.contains(&Kind::Antigravity) {
                return Err("running");
            }
            if held.contains(&Kind::Other) || held.contains(&Kind::Ours) {
                return Err("held");
            }
            return Ok(());
        }
        if attempt < 12 {
            sleep(Duration::from_millis(250))
        }
    }
    Err("unknown")
}

fn failure(e: io::Error) -> &'static str {
    match plug_inst::cause(&e) {
        Cause::Held => "held",
        Cause::Busy => "busy",
        Cause::Foreign => "edited",
        Cause::Other => "failed",
    }
}

fn execute(
    site: &Site,
    home: &Path,
    app: &Path,
    task: Task<'_>,
    found: impl FnOnce() -> bool,
    free: impl FnOnce() -> Answer<()>,
) -> Answer<&'static str> {
    if matches!(task, Task::Check(Some(_), _)) && !found() {
        return Err("desktop");
    }
    if let Task::Restore(id) = task {
        return site
            .restore_publication(id, |_| {})
            .map(|()| "ok")
            .map_err(failure);
    }
    let incoming = match task {
        Task::Check(Some(to), allow) | Task::Publish(to, allow, _) => {
            Some((to, allow, release(app, home, &site.target(), to)?))
        }
        _ => None,
    };
    let checked = match check(site, home, incoming.as_ref()) {
        Err("foreign" | "another") if incoming.is_none() => {
            if matches!(task, Task::Remove) {
                site.end_publication().map_err(failure)?;
            }
            return Ok("skipped");
        }
        review => review?,
    };
    free()?;
    let out = match task {
        Task::Publish(_, _, id) => {
            let (_, _, files) = incoming.ok_or("payload")?;
            site.publish_reviewed(checked, Some((&files, id)), |_| {})
                .map_err(failure)
        }
        Task::Remove => site
            .publish_reviewed(checked, None, |_| {})
            .map_err(failure),
        _ => return Ok("ok"),
    }?;
    Ok(if out.kept.is_empty() && out.changed.is_empty() {
        "ok"
    } else {
        "saved"
    })
}

fn release(app: &Path, home: &Path, target: &Path, edition: Edition) -> Answer<Payload> {
    let root = app.join("antigravity-plugin");
    let get = |name: &str| plain_file(&root.join(name)).map_err(|_| "payload");
    let files = payload::payload(
        home,
        target,
        edition,
        &get(r"sidecars\relay\relay.exe")?,
        &get(r"scripts\on_stop.exe")?,
        &get(r"mcp\run_mcp.exe")?,
    )
    .ok_or("payload")?;
    for (name, bytes) in payload::TEMPLATES {
        if get(&name.replace('/', "\\"))? != bytes {
            return Err("payload");
        }
    }
    for (name, bytes) in &files {
        if name.starts_with("skills/")
            && plain_file(&app.join(name.replace('/', "\\"))).map_err(|_| "payload")? != *bytes
        {
            return Err("payload");
        }
    }
    let manifest = get("plugin.json")?;
    if files.get("plugin.json") != Some(&manifest) {
        return Err("payload");
    }
    Ok(files)
}

fn document(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()
}

fn check(site: &Site, home: &Path, new: Option<&(Edition, bool, Payload)>) -> Answer<Review> {
    let target = site.target();
    let descriptor = match plain_file(&target.join("plugin.json")) {
        Ok(bytes) => bytes,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidData
            ) =>
        {
            let review = site.review(&[]).map_err(|_| "foreign")?;
            return if review.version().is_none() {
                Ok(review)
            } else {
                Err("foreign")
            };
        }
        Err(e) => return Err(failure(e)),
    };
    let row = document(&descriptor).ok_or("foreign")?;
    if row.get("name").and_then(Value::as_str) != Some(PLUGIN_NAME) {
        return Err("foreign");
    }
    let binding_error = if new.is_some() { "edited" } else { "foreign" };
    let bytes = plain_file(&target.join(SIDE)).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::InvalidData | io::ErrorKind::NotADirectory => {
            binding_error
        }
        _ => failure(e),
    })?;
    let side = document(&bytes).ok_or(binding_error)?;
    let recorded = Path::new(
        side.pointer("/env/ANTIGRAVITY_AUTO_RESUME_RELAY_HOME")
            .and_then(Value::as_str)
            .ok_or("another")?,
    );
    if !plug_inst::same_directory(home, recorded).map_err(|_| "another")? {
        return Err("another");
    }
    // Python rendered the path into several files. Its original spelling
    // belongs to the old catalogue, never to the incoming installation.
    let originals = payload::originals(recorded, &target).ok_or("store")?;
    let review = if let Some((to, allow, _)) = new {
        let current = row
            .get("version")
            .and_then(Value::as_str)
            .ok_or("version")?;
        if version(current).map_err(|_| "version")? < version("0.1.0").map_err(|_| "version")? {
            return Err("version");
        }
        let edition = match side
            .pointer("/env/ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION")
            .and_then(Value::as_str)
        {
            Some("standard") => Edition::Standard,
            Some("advanced") => Edition::Advanced,
            _ => return Err("edition"),
        };
        if to != &edition && !allow {
            return Err("edition");
        }
        let review = site.review(&originals).map_err(failure)?;
        if review.version() != Some(current) {
            return Err("edited");
        }
        review
    } else {
        site.review_removal(&originals).map_err(failure)?
    };
    if !review
        .matches("plugin.json", &descriptor)
        .map_err(failure)?
        || !review
            .matches("sidecars/relay/sidecar.json", &bytes)
            .map_err(failure)?
    {
        return Err("edited");
    }
    Ok(review)
}
