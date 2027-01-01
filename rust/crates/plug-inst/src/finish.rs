use super::*;

impl Change<'_> {
    pub(super) fn finish(self, out: &mut Outcome, event: &impl Fn(&str)) -> Result<()> {
        let Change {
            site,
            beside,
            old,
            incoming,
            scope,
            helper,
            edit,
        } = self;
        let target = site.target();
        let (id, draft) = fresh(site, beside)?;
        let held = directory(&draft)?;
        event("draft");
        if !beside && let Some(image) = &incoming {
            stage(site, &draft, image, event)?;
        }
        let backup = edit.as_ref().and_then(|e| e.before.as_ref());
        if let Some(data) = backup {
            write(&draft.join("settings.before"), data)?;
            event("copied");
        }
        if let Some(e) = &edit {
            write(&draft.join("replacement"), &e.after)?;
            event("prepared");
        }
        let plan = Plan {
            beside,
            id,
            target: target.clone(),
            settings: site.settings.clone(),
            old: old.as_ref().map(|o| o.mark.clone()),
            new: incoming.as_ref().map(|image| image.mark.clone()),
            changed: old.as_ref().map(|o| o.changed.clone()).unwrap_or_default(),
            edit: edit.is_some(),
        };
        write(&draft.join("plan.json"), &encode(&plan)?)?;
        event("planned");
        if let Some(scope) = scope {
            setup::remember(site, &draft, scope, &plan, event)?;
        }
        drop(held);
        move_to(&draft, &site.state.join("active"), false)?;
        event("armed");
        let mut wait = SwapWait::default();
        let mut publish = || -> Result<()> {
            if beside {
                beside::prepare(site, &plan, incoming.as_ref(), event)?;
            }
            if let Some(helper) = helper {
                let prior = old.as_ref().ok_or_else(|| bad("no old helper"))?;
                let name = site.product.spec().helper;
                let _target = directory(&target)?;
                let path = target.join(name);
                let hash = digest(&read(&path, disk::TOTAL)?)?;
                require(
                    prior.manifest.files.get(name) == Some(&hash),
                    "unowned helper",
                )?;
                windows::stop(helper, &path)?;
                event("stopped");
            }
            swap(site, &plan, edit.as_ref(), event, &mut wait)
        };
        if let Err(e) = publish() {
            return Err(match recover(site, event) {
                Ok(Some(found)) if found.aside => named(&e, &found.archive),
                Ok(_) => e,
                Err(other) => named(
                    &fault(cause(&e), format!("{e}; going back failed too: {other}")),
                    &site.state.join("active"),
                ),
            });
        }
        if beside {
            require(
                beside::settle(site, &plan, &mut wait, event)?.0,
                "publication incomplete",
            )?;
        }
        // The change is complete. If a program holds the folder, the next run moves it away.
        let history = archive(site, &plan.id, true, &mut wait).unwrap_or_else(|_| {
            let active = site.state.join("active");
            out.kept.push(active.clone());
            active
        });
        event("committed");
        out.changed.extend(plan.changed);
        out.settings_copy = backup.map(|_| history.join("settings.before"));
        out.archive = Some(history);
        Ok(())
    }
}
