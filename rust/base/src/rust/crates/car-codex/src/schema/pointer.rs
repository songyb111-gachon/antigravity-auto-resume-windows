//! Bounded local references in generated schemas.
use super::*;

fn pointer<'a>(mut node: &'a Value, target: &str) -> Option<&'a Value> {
    for (depth, token) in target.strip_prefix("#/")?.split('/').enumerate() {
        if depth >= 32 || token.split('~').skip(1).any(|s| !s.starts_with(['0', '1'])) {
            return None;
        }
        let key = token.replace("~1", "/").replace("~0", "~");
        node = match node {
            Value::Array(items)
                if key == "0" || matches!(key.as_bytes().first(), Some(b'1'..=b'9')) =>
            {
                items.get(key.parse::<usize>().ok()?)?
            }
            _ => get(node, &key)?,
        };
    }
    Some(node)
}

/// Resolve only local JSON pointers. A cycle cannot terminate within the hop budget.
pub fn reference<'a>(document: &'a Value, schema: Option<&'a Value>) -> Option<&'a Value> {
    let mut node = schema?;
    for hop in 0..=8 {
        let Value::Object(map) = node else {
            return None;
        };
        match map.get("$ref") {
            Some(Value::Str(target)) if hop < 8 => node = pointer(document, target.as_str()?)?,
            Some(_) => return None,
            None => return Some(node),
        }
    }
    None
}

/// `_properties(document, schema, depth)`: the field names `schema` has, through `$ref` and its alternatives; none where
/// it describes no object at all.
pub fn properties(
    document: &Value,
    schema: Option<&Value>,
    depth: usize,
) -> Py<Option<Vec<Vec<u8>>>> {
    // One budget across all branches. A recursive composition or unresolved
    // reference invalidates the whole field list, even beside valid fields.
    let mut remaining = 4096;
    let fields = collect(document, schema, depth, &mut remaining)?;
    Ok(fields.filter(|_| remaining > 0))
}

fn collect(
    document: &Value,
    schema: Option<&Value>,
    depth: usize,
    remaining: &mut usize,
) -> Py<Option<Vec<Vec<u8>>>> {
    if depth > 6 || *remaining == 0 {
        *remaining = 0;
        return Ok(None);
    }
    *remaining -= 1;
    let Some(resolved) = reference(document, schema) else {
        if schema.is_some_and(|node| get(node, "$ref").is_some()) {
            *remaining = 0;
        }
        return Ok(None);
    };
    let schema = resolved;
    let mut found: Option<Vec<Vec<u8>>> = match get(schema, "properties") {
        Some(Value::Object(map)) => Some(map.keys().map(|key| key.as_bytes().to_vec()).collect()),
        _ => None,
    };
    for keyword in ["anyOf", "oneOf", "allOf"] {
        for item in items(get(schema, keyword))? {
            let branch = collect(document, Some(&item), depth + 1, remaining)?;
            if *remaining == 0 {
                return Ok(None);
            }
            if let Some(inner) = branch {
                let held = found.get_or_insert_with(Vec::new);
                for name in inner {
                    if !held.contains(&name) {
                        held.push(name);
                    }
                }
            }
        }
    }
    Ok(found)
}
