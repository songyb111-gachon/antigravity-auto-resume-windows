//! DashboardPages.DiagnosticsSteps. Reads belong to Data, actions to their issuer.
use crate::{
    data::{Data, Read},
    display::Words,
    page::{Effect, Key, Message, Page, View},
    pages::statistics::rows,
    prompts,
};
use car_machine::json::{Map, Value};
use car_ui::{
    chrome::Spoken,
    controls::button::{Button, Weight},
    layout::{Place, Style},
    tree::NodeId,
};
#[cfg(test)]
#[path = "diagnostics/gaps.rs"]
mod gaps;
#[path = "diagnostics/health.rs"]
mod health;
#[cfg(test)]
#[path = "diagnostics/tests.rs"]
mod tests;
use health::{Health, stopped};

pub fn create() -> Box<dyn Page> {
    Box::<Diagnostics>::default()
}
const BUTTONS: [Key; 10] = [
    "action.export",
    "action.open_logs",
    "action.check_updates",
    "action.repair",
    "action.stop_watcher",
    "action.search_logs",
    "action.demo",
    "action.pick_version",
    "action.detection_check",
    "action.own_report",
];
/// What asks and changes nothing: no action in flight takes these away.
pub(crate) const FREE: [Key; 4] = [
    "action.open_logs",
    "action.search_logs",
    "action.detection_check",
    "action.own_report",
];
const READS: [Read; 3] = [Read::Plugin, Read::Access, Read::Host];

#[derive(Default)]
struct Diagnostics {
    locale: String,
    model: Health,
    compat: crate::compat::Compatibility,
    reads: crate::compat::Supplements,
    parts: Option<Parts>,
    maintenance: crate::maintenance::Maintenance,
    saved_update: Option<Option<String>>,
}
struct Parts {
    health: health::Parts,
    buttons: Vec<NodeId>,
    revision: Option<u64>,
    host_loading: bool,
    results: [Option<Map>; 3],
}
impl Parts {
    fn build(v: &mut View<'_>, compat: &mut crate::compat::Compatibility) -> Self {
        let root = rows::page(v);
        let grid = rows::pair(v, root);
        let health = health::Parts::build(v, grid);
        let tools = rows::card(v, grid, "diag.tools");
        let buttons = BUTTONS
            .into_iter()
            .filter(|key| {
                *key != "action.own_report"
                    || (!car_brand::names::lacks("engine")
                        && !car_brand::names::lacks("compatibility"))
            })
            .map(|key| {
                let id = v.button(tools, key, &v.word(key), Weight::Plain);
                v.tree.set_style(id, Style::default().place(Place::Start));
                rows::group(v, tools, Style::default().least(0., 9.));
                id
            })
            .collect();
        compat.build(v, root);
        if v.plug.diagnostics_cards().is_some() {
            v.nodes.extension = Some(rows::group(v, root, rows::column(14.)));
        }
        Self {
            health,
            buttons,
            revision: None,
            host_loading: false,
            results: Default::default(),
        }
    }
    fn changed(&mut self, d: &Data, reads: &crate::compat::Supplements) -> bool {
        if self.revision == Some(d.snapshot_revision)
            && self.host_loading == d.loading(Read::Host)
            && READS
                .iter()
                .zip(&self.results)
                .all(|(r, old)| reads.get(d, *r) == old.as_ref())
        {
            return false;
        }
        self.revision = Some(d.snapshot_revision);
        self.host_loading = d.loading(Read::Host);
        self.results = READS.map(|r| reads.get(d, r).cloned());
        true
    }
    fn buttons(&self, v: &mut View<'_>, busy: bool) {
        let d = v.data;
        let watcher = v.word(if stopped(d) {
            "action.start"
        } else {
            "action.stop_watcher"
        });
        v.tree
            .change::<Spoken<Button>>(self.buttons[4], |b| b.0.set_text(&watcher));
        for (&id, key) in self.buttons.iter().zip(BUTTONS) {
            if FREE.contains(&key) {
                v.free(id, true);
                continue;
            }
            v.enable(
                id,
                !busy
                    && match key {
                        "action.check_updates" | "action.pick_version" => !d.busy.managed,
                        "action.stop_watcher" => !d.busy.starting,
                        _ => true,
                    },
            )
        }
    }
}
impl Page for Diagnostics {
    fn version(&mut self, fact: crate::page::VersionFact, data: &Data) {
        use crate::page::VersionFact::*;
        let words = Words {
            locale: &self.locale,
            data,
        };
        self.maintenance.fact = match fact {
            Installing => {
                self.saved_update = Some(self.maintenance.fact.take());
                Some(words.s("diag.update_installing"))
            }
            Restore => match self.saved_update.take() {
                Some(previous) => previous,
                None => return,
            },
            Installed(version) => {
                self.saved_update = None;
                Some(words.field("diag.update_installed", "version", &version))
            }
        };
        self.maintenance.changed = true;
    }
    fn installation(&self) -> crate::page::Installation {
        if self.maintenance.installing() {
            crate::page::Installation::Running
        } else {
            crate::page::Installation::Idle
        }
    }
    fn working(&self) -> bool {
        self.maintenance.working()
    }
    fn build(&mut self, v: &mut View<'_>) {
        self.locale = v.locale.to_owned();
        self.parts = Some(Parts::build(v, &mut self.compat))
    }
    fn update(&mut self, v: &mut View<'_>) {
        let parts = self.parts.as_mut().unwrap();
        self.compat.update(
            v,
            self.reads.get(v.data, Read::Compatibility),
            !self.maintenance.busy(),
        );
        let changed = std::mem::take(&mut self.maintenance.changed);
        if parts.changed(v.data, &self.reads) || changed {
            self.model.read(
                &Words {
                    locale: v.locale,
                    data: v.data,
                },
                self.maintenance.fact.as_deref(),
                &self.reads,
            );
            parts
                .health
                .write(v, &self.model, self.maintenance.checking)
        }
        parts.buttons(v, self.maintenance.busy())
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        match m {
            Message::Press(key)
                if !FREE.contains(&key) && (d.busy.waiting() || self.maintenance.blocks()) => {}
            Message::Press("action.stop_watcher") if stopped(d) => {
                prompts::watcher(&self.locale, &Message::Press("start"), d, out)
            }
            Message::Reply("start", _) => prompts::watcher(&self.locale, &m, d, out),
            Message::Press("action.pick_version")
                if d.busy.managed
                    || crate::maintenance::refused(
                        &Words {
                            locale: &self.locale,
                            data: d,
                        },
                        out,
                    ) => {}
            Message::Reply("demo", a) => {
                prompts::report(&self.locale, &a, out);
                if let Ok(car_surface::wire::Reply::Ok(m)) = a
                    && let Some(result) = crate::display::object(&m, "result")
                    && let Some(demo) = crate::data::Demo::new(result, d, &self.locale)
                {
                    out.push(Effect::Demo(Box::new(demo)));
                }
            }
            Message::Press(
                key @ ("action.search_logs"
                | "action.demo"
                | "action.pick_version"
                | "action.detection_check"
                | "action.own_report"),
            ) => {
                let tool = match key {
                    "action.search_logs" => "logs",
                    "action.demo" => "demo",
                    "action.pick_version" => "versions",
                    "action.detection_check" => "detection-check",
                    _ => "own-report",
                };
                out.push(Effect::Tool(tool, Value::Null))
            }
            Message::Press("diag.compat_refresh") => {
                if self.compat.refresh(
                    &Words {
                        locale: &self.locale,
                        data: d,
                    },
                    crate::compat::install_free,
                    out,
                ) {
                    self.reads.reread(d, out)
                }
            }
            Message::Reply("compat-refresh", a) => self.compat.finish(
                &Words {
                    locale: &self.locale,
                    data: d,
                },
                a,
                &mut self.reads,
                out,
            ),
            _ => self.maintenance.receive(
                m,
                &Words {
                    locale: &self.locale,
                    data: d,
                },
                &mut self.compat,
                &mut self.reads,
                out,
            ),
        }
    }
    fn render(
        &mut self,
        _: car_ui::render_job::window::Frame<'_>,
        v: &mut View<'_>,
        _: &car_ui::render_job::Answers,
        _: &mut Vec<String>,
    ) {
        // The job settles the four reads before supplying its busy and scroll states.
        self.parts
            .as_ref()
            .unwrap()
            .buttons(v, self.maintenance.busy())
    }
}
