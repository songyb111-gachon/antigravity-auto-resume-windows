use super::*;
pub fn build(rows: &mut Rows, v: &mut View<'_>, stack: Id, m: &Model) {
    let p = card(v, stack, "group.limits");
    help(v, p, "help.limits");
    for (n, f) in m.fields() {
        if text(f, "group") != Some("limits") {
            continue;
        }
        rows.field(v, p, m, n);
        match n {
            "max_chain_continuations" => {
                let b = group(v, p, column(0.).pad(pad(0., 2., 8.)));
                let mut warning = car_ui::callout::Callout::new(v.word("warn.high_limits"));
                warning.mirrored = v.room.flow == car_ui::layout::Flow::RightToLeft;
                warning.current_width = v.room.width as f32 / v.room.scale - 330.;
                let id = put(v, b, Style::default(), warning);
                v.nodes.name("warn.high_limits", id);
                warn(v, m);
            }
            "retry_jitter" => {
                let id = line(v, p, retry(&words(v), m), Token::Secondary);
                v.nodes.name("retry.preview", id);
            }
            _ => {}
        }
    }
}
/// The room the warning stands in goes with it.
pub fn warn(v: &mut View<'_>, m: &Model) {
    if let Some(id) = v.nodes.id("warn.high_limits") {
        v.tree.show(v.tree.holder(id).unwrap(), high(m));
        v.tree.show(id, high(m))
    }
}
pub fn high(m: &Model) -> bool {
    m.fields().any(|(n, f)| {
        text(f, "group") == Some("limits")
            && f.contains_key("high")
            && number(&m.values, n) > number(f, "high")
    })
}
pub fn duration(w: &Words<'_>, n: i64) -> String {
    let unit = |key, n| w.field(key, "n", n);
    if n < 60 {
        return unit("time.seconds", n);
    }
    let (mut label, tail) = if n < 3600 {
        (unit("time.minutes", n / 60), unit("time.seconds", n % 60))
    } else {
        (
            unit("time.hours", n / 3600),
            unit("time.minutes", n % 3600 / 60),
        )
    };
    if (if n < 3600 { n % 60 } else { n % 3600 / 60 }) > 0 {
        label.push(' ');
        label.push_str(&tail)
    }
    if n >= 3600 && n % 60 != 0 {
        label.push(' ');
        label.push_str(&unit("time.seconds", n % 60));
    }
    label
}
pub fn waits(m: &Model) -> Option<Vec<i64>> {
    let timing = m.get("retry_timing");
    if timing == "custom" {
        return (1..=5)
            .map(|i| {
                let name = format!("retry_wait_{i}");
                let f = m.field(&name)?;
                let seconds = object(f, "seconds")?;
                let value = m.get(&name);
                if seconds.contains_key(value) {
                    Some(number(seconds, value) as i64)
                } else {
                    own::amount(object(f, "custom")?, value)
                }
            })
            .collect();
    }
    let choices = object(m.field("retry_timing")?, "waits")?;
    Some(
        items(choices, timing)
            .iter()
            .filter_map(|v| match v {
                Value::Int(i) => i.as_i64(),
                Value::Float(n) => Some(n.round_ties_even() as i64),
                _ => None,
            })
            .collect(),
    )
}
pub fn retry(w: &Words<'_>, m: &Model) -> String {
    let Some(times) = waits(m).filter(|l| !l.is_empty()) else {
        return String::new();
    };
    let values = times
        .into_iter()
        .map(|n| duration(w, n))
        .collect::<Vec<_>>()
        .join(" · ");
    let mut preview = w.field("retry.preview", "waits", values);
    if m.on("retry_jitter") {
        preview.push(' ');
        preview.push_str(&w.s("retry.preview_jitter"))
    }
    preview
}
