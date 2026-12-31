//! Account reads cross the same bridge as all other cards. The window never opens a sign-in file.
use crate::{frame::*, keep_on::button, model::*, page::Features};
use car_machine::json::{Map, Value};
use car_ui::{theme::Token, tree::NodeId};
use car_window::{
    display::{items, yes},
    page::{Effect, Key, View},
};
pub const ACCOUNT: Key = "account_switch";
pub const AUTO: Key = "account_auto_switch";
fn restartable(s: &str) -> bool {
    matches!(
        s,
        "ask" | "not_now" | "not_ended" | "not_started" | "restart_failed"
    )
}
pub fn poll(m: &Map) -> bool {
    get(m, "switch") == "waiting"
        || get(m, "restart") == "restarting"
        || restartable(get(m, "restart")) && !items(m, "busy").is_empty()
}
impl Catalog {
    pub fn plan(&self, m: &Map) -> Option<String> {
        let plan = get(m, "plan");
        match plan {
            "other" => Some(self.w("account.plan_other")),
            "free" | "plus" | "pro" | "team" | "business" | "enterprise" | "edu" => {
                Some(format!("{}{}", plan[..1].to_ascii_uppercase(), &plan[1..]))
            }
            _ => None,
        }
    }
    pub fn account_line(&self, m: &Map) -> String {
        if get(m, "switch") == "waiting" {
            return self.w("account.waiting");
        }
        if m.get("present") == Some(&Value::Bool(false)) {
            return self.w("account.signed_out");
        }
        if !yes(m, "present") {
            return self.w("account.unknown");
        }
        let mut parts: Vec<_> = self.plan(m).into_iter().collect();
        let mask = get(m, "mask");
        if !mask.is_empty() {
            parts.push(mask.into())
        } else if get(m, "kind") == "apikey" {
            parts.push(self.w("account.api_key"))
        }
        if parts.is_empty() {
            self.w("account.signed_in_only")
        } else {
            self.fill("account.signed_in", "account", parts.join(" · "))
        }
    }
    fn current_account(&self) -> Option<&Map> {
        if self.open != ACCOUNT || !standing(self.row()?) {
            return None;
        }
        self.cards.get("advanced-account")
    }
    pub fn account(&self, v: &mut View<'_>, p: NodeId) {
        let Some(m) = self.current_account() else {
            return;
        };
        let panel = card(v, p, self.w("account.title"));
        line(v, panel, self.account_line(m), Token::Ink);
        line(
            v,
            panel,
            self.w(&format!("account.result.{}", get(m, "switch"))),
            Token::Secondary,
        );
        if !yes(m, "button") {
            line(
                v,
                panel,
                self.w(if yes(m, "measurement_failed") {
                    "account.guidance_failed"
                } else {
                    "account.guidance"
                }),
                Token::Secondary,
            );
            return;
        }
        let restart = get(m, "restart");
        if restart == "restarting" {
            line(
                v,
                panel,
                self.w("account.restart.restarting"),
                Token::Secondary,
            );
            return;
        }
        let result = match restart {
            "restarted_signed_out" => "signed_out",
            "restart_failed" => "failed",
            s => s,
        };
        line(
            v,
            panel,
            self.w(&format!("account.restart.result.{result}")),
            Token::Secondary,
        );
        if restartable(restart) {
            line(
                v,
                panel,
                self.w(if restart == "not_now" {
                    "account.restart.needed"
                } else {
                    "account.restart.ask"
                }),
                Token::Ink,
            );
            line(v, panel, self.w("account.restart.help"), Token::Secondary);
            let clear = items(m, "busy").is_empty();
            if !clear {
                line(v, panel, self.w("account.restart.busy"), Token::Secondary);
            }
            button(
                v,
                panel,
                "restart.now",
                &self.w("account.restart.button"),
                clear,
            );
            if restart != "not_now" {
                button(
                    v,
                    panel,
                    "restart.later",
                    &self.w("account.restart.not_now"),
                    true,
                );
            }
            return;
        }
        if yes(m, "unmeasured") {
            line(v, panel, self.w("account.unmeasured"), Token::Secondary);
        }
        line(v, panel, self.w("account.button_help"), Token::Secondary);
        button(
            v,
            panel,
            "account.switch",
            &self.w("account.button"),
            get(m, "switch") != "waiting",
        );
    }
}
impl Features {
    pub fn account_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        let c = &self.c;
        let Some(m) = c.current_account().filter(|a| yes(a, "button")) else {
            return;
        };
        let r = get(m, "restart");
        if restartable(r) {
            if k == "restart.now" && items(m, "busy").is_empty() {
                self.ask(
                    "advanced-account-restart",
                    fields([("now", true.into())]),
                    c.w("confirm.account_restart"),
                    c.w("account.restart.button"),
                    out,
                )
            } else if k == "restart.later" && r != "not_now" {
                self.act(
                    "advanced-account-restart",
                    fields([("now", false.into())]),
                    out,
                )
            }
        } else if k == "account.switch" && r != "restarting" && get(m, "switch") != "waiting" {
            self.ask(
                "advanced-account-switch",
                Map::new(),
                c.w("confirm.account_switch"),
                c.w("account.button"),
                out,
            )
        }
    }
}
#[test]
fn only_the_mask_and_known_plan_are_shown() {
    let c = Catalog {
        words: crate::tests::english(),
        locale: "en".into(),
        ..Default::default()
    };
    let s = c.account_line(&crate::tests::map(
        r#"{"present":true,"mask":"a***","plan":"plus","email":"private"}"#,
    ));
    assert!(s.contains("a***") && s.contains("Plus") && !s.contains("private"));
    assert!(poll(&crate::tests::map(
        r#"{"restart":"ask","busy":["work"]}"#
    )));
}
