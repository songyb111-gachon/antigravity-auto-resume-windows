mod activity;
mod devices;
mod surface;
mod usage;
use serde_json::{Value, json};
use std::{ffi::OsString, path::PathBuf, time::Instant};

pub struct Inputs {
    desktop: PathBuf,
    product: Option<PathBuf>,
    cli: Option<PathBuf>,
    plugins: Option<PathBuf>,
    programs: Option<PathBuf>,
    now: f64,
}

impl Inputs {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let (mut desktop, mut cli, mut plugins, mut programs, mut now) =
            (None, None, None, None, None);
        let mut product = None;
        while let Some(flag) = args.next() {
            let value = args.next()?;
            let slot = match flag.to_str()? {
                "--desktop" => &mut desktop,
                "--product" => &mut product,
                "--cli" => &mut cli,
                "--plugins" => &mut plugins,
                "--programs" => &mut programs,
                "--now" if now.is_none() => {
                    let t = value.to_str()?.parse::<f64>().ok()?;
                    if !(946684800.0..=4102444800.0).contains(&t) {
                        return None;
                    }
                    now = Some(t);
                    continue;
                }
                _ => return None,
            };
            if value.is_empty()
                || value.to_string_lossy().starts_with("--")
                || slot
                    .replace(std::path::absolute(PathBuf::from(value)).ok()?)
                    .is_some()
            {
                return None;
            }
        }
        Some(Self {
            desktop: desktop?,
            product,
            cli,
            plugins,
            programs,
            now: now?,
        })
    }

    pub fn report(&self) -> Value {
        let mut out = json!({"format":"antigravity-auto-resume/look/1","took":{}});
        let start = Instant::now();
        let usage = usage::Usage::read(&self.desktop, self.cli.as_deref(), self.now);
        if let Some(took) = out.get_mut("took").and_then(Value::as_object_mut) {
            took.insert("usage".into(), json!(start.elapsed().as_millis()));
        }
        let mut part = |name: &'static str, read: &dyn Fn() -> Value| {
            let start = Instant::now();
            let value = read();
            if let Some(map) = out.as_object_mut() {
                map.insert(name.into(), value);
            }
            if let Some(map) = out.get_mut("took").and_then(Value::as_object_mut) {
                map.insert(name.into(), json!(start.elapsed().as_millis()));
            }
        };
        part("desktop", &|| {
            surface::read(
                &usage,
                &self.desktop,
                None,
                self.cli.as_deref(),
                self.product.as_deref(),
                self.now,
            )
        });
        if let Some(cli) = &self.cli {
            part("agy", &|| {
                surface::read(
                    &usage,
                    cli,
                    Some(&self.desktop),
                    None,
                    self.product.as_deref(),
                    self.now,
                )
            });
        }
        part("relay", &|| {
            self.product
                .as_deref()
                .map_or(json!("not asked"), |home| devices::relay(home, self.now))
        });
        if let Some(root) = &self.plugins {
            part("plugin", &|| devices::plugin(root, self.product.as_deref()));
        }
        if let Some(root) = &self.programs {
            part("program", &|| {
                devices::program(root, self.product.as_deref())
            });
        }
        out.sort_all_objects();
        out
    }
}
