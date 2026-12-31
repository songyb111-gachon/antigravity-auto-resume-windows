//! The agreement check, ledger spend, owner and event share the consent transaction.
use super::*;

impl Store {
    /// `reserve(interruption_id, now, ...)`.
    pub fn reserve(&self, interruption_id: &str, now: f64, options: &Claim) -> Result<bool> {
        Ok(self.reserve_detailed(interruption_id, now, options)?.0)
    }

    /// `reserve_detailed(interruption_id, now, ...)`: (claimed, refusing gate, reason). The gate vector is
    /// persisted whether the claim is granted or refused.
    pub fn reserve_detailed(
        &self,
        interruption_id: &str,
        now: f64,
        options: &Claim,
    ) -> Result<Claimed> {
        self.reserve_ledgered(interruption_id, now, options, None)
    }

    /// `reserve_detailed(..., ledger=plug)`: the claim with the plug's ledger asked last (P11, `_ledger_holds`) where
    /// the claim is plugged and every check of core's granted it. With no `ledger` a plugged claim's ledger defers.
    pub fn reserve_ledgered(
        &self,
        interruption_id: &str,
        now: f64,
        options: &Claim,
        ledger: Option<&Guarded>,
    ) -> Result<Claimed> {
        check_now(now)?;
        if options.gates.is_some() && options.limits.is_none() {
            return Err(Error::store(
                "A gate vector needs the budget limits it was evaluated with",
            ));
        }
        self.transaction(|connection| {
            let settings = read_settings(connection)?;
            let Some(row) = self.row(connection, interruption_id)? else {
                return Ok(refused("identity", "unknown_record"));
            };
            if let Some(window) = options.resend {
                return self.resend_claim(connection, &settings, &row, now, options, window, ledger);
            }
            let mut vector = options.gates.clone().unwrap_or_default();
            vector.set("consent", consent(connection, &settings, &row)?);
            let others = others_in_flight(connection, get(&row, "thread_id"), interruption_id)?;
            let thread = text_of(&row, "thread_id").ok_or_else(|| Error::store("Invalid thread_id"))?;
            let plug = self.check_open(connection, thread, interruption_id, others)?;
            vector.set("submission_safe", gate_submission_safe(&row, others));
            vector.set(
                "schedule",
                gate_schedule(&row, now, options.quiet_until, early_claim(&row, options), false),
            );
            if let Some(limits) = &options.limits {
                for (name, found) in gate_budgets(&row, limits, is_usage(&row)) {
                    vector.set(name, found);
                }
            }
            if options.forced {
                forced_claim(&row, now, &mut vector, options);
            }
            let mut refusal = ["consent", "submission_safe", "schedule", "chain_budget", "attempt_budget", "no_progress_budget"]
                .iter()
                .find_map(|name| {
                    vector.get(name).filter(|found| found.0 != PASS).map(|found| (name.to_string(), found.1.clone()))
                });
            if let (None, Some(caps)) = (&refusal, options.caps) {
                refusal = caps_refusal(connection, &row, now, &mut vector, caps, options.forced)?;
            }
            if refusal.is_none() {
                refusal = relaxation_refused(
                    connection,
                    &row,
                    now,
                    &mut vector,
                    options.relaxed.as_deref(),
                    options,
                )?;
            }
            if options.gates.is_some() && refusal.is_none() {
                refusal = first_refusal(&vector).map(|(name, found)| (name.to_string(), found.1));
            }
            if refusal.is_none()
                && options.plugged
                && let Some(ledger) = ledger
                && self.ledger_asked(connection, ledger, &row, now, options)?
            {
                // The edition counts a claim of its own on this conversation, and the record waits as behind one of
                // core's.
                vector.set("submission_safe", gate(WAIT, HELD));
                refusal = Some(("submission_safe".into(), HELD.into()));
            }
            if refusal.is_none() && plug && (!options.plugged || ledger.is_none()) {
                vector.set("submission_safe", gate(WAIT, HELD));
                refusal = Some(("submission_safe".into(), HELD.into()));
            }
            let encoded = options.gates.as_ref().map(|_| encode_gates(&vector));
            if let Some((name, reason)) = refusal {
                if let Some(encoded) = &encoded
                    && has(WAITING, text_of(&row, "state").unwrap_or_default())
                {
                    execute(
                        connection,
                        "UPDATE interruptions SET gate_eval=?, gate_eval_at=?, chain_first_detected_at=? WHERE interruption_id=?",
                        &[crate::schedule::waiting_gates(&row, encoded), Value::Float(now), counted_from(&row, now), string(interruption_id)],
                    )?;
                }
                return Ok(refused(&name, &reason));
            }
            claim_update(
                connection,
                &format!(
                    "UPDATE interruptions SET state='submitting', withdraw_reason=NULL, attempt_count=attempt_count+1, {}, recovery_client_id=CASE WHEN recovery_client_id=? THEN recovery_client_id END, submitted_at=?, last_claim_at=?, last_error=NULL, gate_eval=coalesce(?, gate_eval), gate_eval_at=coalesce(?, gate_eval_at), chain_first_detected_at=? WHERE interruption_id=?",
                    priced(self, connection, &row, false)?
                ),
                &[
                    string(&ids::continuation_client_id(interruption_id)),
                    Value::Float(now),
                    Value::Float(now),
                    crate::value::optional(encoded.as_deref()),
                    if encoded.is_some() { Value::Float(now) } else { Value::Null },
                    counted_from(&row, now),
                    string(interruption_id),
                ],
            )?;
            crate::reservations::grant_core(connection, &row, plug)?;
            event(connection, now, "claim", Event {
                record: Some(&row),
                from_state: text_of(&row, "state"),
                to_state: Some(RecordState::Submitting.as_str()),
                ..Event::default()
            })?;
            Ok((true, None, None))
        })
    }

    /// `_resend_claim`: an uncertain submission claimed once more, only for a plugged claim that carries the schedule
    /// (the NULL plug's never grants one, and the answer says which check held it).
    #[allow(clippy::too_many_arguments)]
    fn resend_claim(
        &self,
        connection: &Connection,
        settings: &Row,
        row: &Row,
        now: f64,
        options: &Claim,
        window: (f64, f64),
        ledger: Option<&Guarded>,
    ) -> Result<Claimed> {
        let (Some(gates), Some(limits)) = (&options.gates, &options.limits) else {
            return Ok(refused("submission_safe", "possibly_sent"));
        };
        if !resend_candidate(row, now, window) {
            return Ok(refused("submission_safe", "possibly_sent"));
        }
        let mut vector = gates.clone();
        vector.set("consent", consent(connection, settings, row)?);
        let others = others_in_flight(
            connection,
            get(row, "thread_id"),
            text_of(row, "interruption_id").unwrap_or_default(),
        )?;
        let plug = self.check_open(
            connection,
            text_of(row, "thread_id").ok_or_else(|| Error::store("Invalid thread_id"))?,
            text_of(row, "interruption_id")
                .ok_or_else(|| Error::store("Invalid interruption_id"))?,
            others,
        )?;
        vector.set(
            "submission_safe",
            if others != 0 {
                gate(WAIT, "other_recovery_in_flight")
            } else {
                gate(PASS, RESEND)
            },
        );
        let mut unscheduled = row.clone();
        set_lit(&mut unscheduled, "next_retry_at", Value::Null);
        vector.set(
            "schedule",
            gate_schedule(&unscheduled, now, options.quiet_until, false, false),
        );
        for (name, found) in gate_budgets(row, limits, is_usage(row)) {
            vector.set(name, found);
        }
        let mut refusal = first_refusal(&vector).map(|(name, found)| (name.to_string(), found.1));
        if let (None, Some(caps)) = (&refusal, options.caps) {
            refusal = caps_refusal(connection, row, now, &mut vector, caps, false)?;
        }
        if refusal.is_none() {
            refusal = relaxation_refused(connection, row, now, &mut vector, None, options)?;
        }
        if refusal.is_none()
            && (!options.plugged
                || !options.carried.contains(&Point::Schedule)
                || match ledger {
                    Some(ledger) => self.ledger_asked(connection, ledger, row, now, options)?,
                    None => plug,
                })
        {
            refusal = Some(("submission_safe".into(), HELD.into()));
        }
        if let Some((name, reason)) = refusal {
            return Ok(refused(&name, &reason));
        }
        claim_update(
            connection,
            "UPDATE interruptions SET state='submitting', withdraw_reason=NULL, attempt_count=attempt_count+1, submitted_at=?, last_claim_at=?, last_error=NULL, gate_eval=?, gate_eval_at=? WHERE interruption_id=?",
            &[
                Value::Float(now),
                Value::Float(now),
                string(&encode_gates(&vector)),
                Value::Float(now),
                get(row, "interruption_id").clone(),
            ],
        )?;
        crate::reservations::grant_core(connection, row, plug)?;
        event(
            connection,
            now,
            "claim",
            Event {
                record: Some(row),
                from_state: text_of(row, "state"),
                to_state: Some(RecordState::Submitting.as_str()),
                ..Event::default()
            },
        )?;
        Ok((true, None, None))
    }

    /// `_ledger_holds(connection, ledger, row, now, carried)` for a claim of core's own record.
    fn ledger_asked(
        &self,
        connection: &Connection,
        ledger: &Guarded,
        row: &Row,
        now: f64,
        options: &Claim,
    ) -> Result<bool> {
        let carried: Vec<Point> = options.carried.iter().copied().collect();
        crate::ledger::ledger_holds(
            connection,
            ledger,
            self.links.as_ref(),
            &Value::Object(row.clone()),
            now,
            &carried,
        )
    }
}

// The first write starts the rollback journal. Keep the two fixed claim
// updates prepared, then add the owner before the event and the commit.
fn claim_update(db: &Connection, sql: &str, values: &[Value]) -> Result<()> {
    let mut statement = db.prepare_cached(sql)?;
    let args = rusqlite::params_from_iter(values.iter().map(crate::value::Sql));
    if statement.execute(args)? != 1 {
        return Err(Error::store("State transaction failed"));
    }
    Ok(())
}
