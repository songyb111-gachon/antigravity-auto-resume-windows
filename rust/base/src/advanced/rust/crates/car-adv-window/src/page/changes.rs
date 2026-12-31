use super::*;

impl Features {
    pub(super) fn changed(&mut self, cmd: Key, args: Map, result: &Map, out: &mut Vec<Effect>) {
        if matches!(
            cmd,
            crate::remote::COPY | "advanced-api-token-new" | "advanced-remote-pair-start"
        ) {
            return self.remote_reply(cmd, &args, result, out);
        }
        if cmd == "advanced-analytics-csv" {
            return self.csv_done(result);
        }
        if cmd.starts_with("advanced-courier") {
            return self.courier_reply(cmd, &args, result, out);
        }
        if cmd.starts_with("advanced-account") {
            return self.account_reply(cmd, &args, result, out);
        }
        let c = &mut self.c;
        let done = yes(result, "done");
        let name = c.name(get(&args, "capability"));
        if done
            && (cmd == "advanced-disarm-all"
                || cmd == "advanced-disarm"
                    && (get(&args, "capability") == c.open
                        || ids(result, "also_off").contains(&c.open)))
        {
            // The list refresh can lag behind the confirmed change.
            c.cards.remove("advanced-courier");
            c.cards.remove("advanced-remote-pair-state");
            self.draft.reset_power();
        }
        if cmd == "advanced-arm"
            && let Some(q) = self.confirm.take()
        {
            if done {
                let key = match (yes(&args, "keep_on"), q.arm.state, q.needs.is_empty()) {
                    (true, _, true) => "keep_on",
                    (true, _, false) => "keep_on_with",
                    (_, "shadow", _) => "watch",
                    (_, _, true) => "on",
                    _ => "on_with",
                };
                self.note = c
                    .fill(&format!("done.{key}"), "name", name)
                    .replace("{names}", &c.names(&q.needs));
            } else if matches!(
                get(result, "refusal"),
                "stale_generation"
                    | "stale_revision"
                    | "stale_confirmation"
                    | "requirement_refused"
            ) {
                for id in q.needs {
                    c.statements.remove(&id);
                }
                if q.arm.round < 2 {
                    self.retry = Some(Arm {
                        round: q.arm.round + 1,
                        ..q.arm
                    });
                }
            }
        } else if done {
            self.note = match cmd {
                "advanced-disarm-all" => c.w("done.all_off"),
                "advanced-disarm" => {
                    let also = c.names(&ids(result, "also_off"));
                    c.fill(
                        if also.is_empty() {
                            "done.off"
                        } else {
                            "done.also_off"
                        },
                        "name",
                        name,
                    )
                    .replace("{names}", &also)
                }
                "advanced-option" if get(result, "warning") == "stop_before_words" => {
                    c.w("warn.stop_before_words")
                }
                "advanced-option" => c.fill("done.option", "name", name),
                "advanced-ceiling" => c.fill("done.hourly", "n", int(&args, "global_hourly")),
                "advanced-rule-add" => {
                    for key in ["rule.tag", "rule.from", "rule.to"] {
                        self.fields.clear_submitted(key);
                    }
                    self.rule_kind = 0;
                    c.w("done.rule_added")
                }
                "advanced-rule-remove" => c.w("done.rule_removed"),
                "advanced-keep-on" => c.fill(
                    if yes(&args, "keep_on") {
                        "done.keep_on"
                    } else {
                        "done.keep_on_off"
                    },
                    "name",
                    name,
                ),
                "advanced-headless-stop" => c.w("done.run_stop"),
                "advanced-send-now" => c.w("done.send_now"),
                "advanced-wording" => {
                    self.fields.clear_submitted(get(&args, "key"));
                    c.fill("done.wording", "name", name)
                }
                "advanced-fleet-save" => {
                    self.fields.clear_submitted("fleet.folder");
                    self.fields.clear_submitted("fleet.alias");
                    c.w("fleet.saved")
                }
                _ => String::new(),
            };
        }
        self.refresh(out);
        if !done && self.retry.is_none() {
            let message = match (cmd, get(result, "refusal")) {
                ("advanced-option", "stale_generation") => self.c.w("refused.choice"),
                ("advanced-option", "option_invalid") => self.c.w("refused.option"),
                ("advanced-option", "option_order") => self.c.w("refused.option_order"),
                ("advanced-ceiling", "stale_generation") => self.c.w("refused.hourly"),
                (
                    "advanced-rule-add" | "advanced-rule-remove",
                    "unknown_rule" | "stale_generation",
                ) => self.c.w("refused.choice"),
                ("advanced-rule-add", "rules_full") => self.c.w("rules.full"),
                (
                    "advanced-rule-add",
                    k @ ("rule_shape" | "rule_known" | "rule_decision" | "rule_range"
                    | "rule_overlap"),
                ) => self.c.w(&format!("refused.{k}")),
                (_, "not_on") => self.c.w("refused.not_on"),
                ("advanced-wording", "wording_invalid") => {
                    let why = self
                        .c
                        .w(&format!("refused.wording.{}", get(result, "problem")));
                    if why.is_empty() {
                        self.c.w("refused.other")
                    } else {
                        why
                    }
                }
                ("advanced-fleet-save", _) => {
                    let problem = get(result, "problem");
                    let s = self.c.fleet_stand(problem);
                    if problem == "alias" {
                        self.c.w("fleet.refused_alias")
                    } else if !s.is_empty() {
                        s
                    } else {
                        self.c.card_error(result)
                    }
                }
                _ => self.c.refusal(result),
            };
            self.tell(message, out)
        }
    }
}
