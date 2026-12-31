use super::*;

pub(super) fn warning(speech: &Speech, detail: &Value, kind: &Value) -> Py<Map> {
    let get = |name: &str| pyval::get(detail, name).unwrap_or(&car_machine::json::NULL);
    let mut content = notify::near_limit_content(
        speech,
        get("minutes"),
        get("percent"),
        get("reset_at"),
        kind,
    )?;
    if notify::near_limit_kind(kind).is_none()
        && let Some(pool) = car_machine::domain::usage::pool(pyval::get(detail, "bucket").ok())
        && let Some(body) = content.get("body").and_then(pyval::text)
    {
        let label = speech
            .text(&format!("usage.pool.{pool}"), &[])
            .unwrap_or_else(|_| pool.into());
        content.insert("body".into(), Value::from(format!("{label}: {body}")));
    }
    Ok(content)
}
