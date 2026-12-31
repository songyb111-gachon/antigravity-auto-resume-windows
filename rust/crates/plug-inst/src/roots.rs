use super::*;
fn disjoint(a: &Path, b: &Path) -> Result<()> {
    let a = PathBuf::from(text(a)?.to_uppercase());
    let b = PathBuf::from(text(b)?.to_uppercase());
    require(
        !a.starts_with(&b) && !b.starts_with(&a),
        "overlapping paths",
    )
}

pub(super) fn roots(site: &Site, beside: bool) -> Result<Vec<File>> {
    if beside {
        disk::absolute(&site.parent)?;
        disk::absolute(&site.state)?;
        windows::local_drive(&site.parent)?;
        windows::local_drive(&site.state)?;
    }
    let mut held = disk::pin(&site.parent)?;
    held.extend(disk::pin(&site.state)?);
    disjoint(&site.state, &site.target())?;
    let drive = |p: &Path| p.components().next().map(|c| c.as_os_str().to_owned());
    require(
        !beside || matches!(site.product, Product::Antigravity),
        "different volumes",
    )?;
    require(
        site.product.spec().setting.is_some() == site.settings.is_some(),
        "settings argument",
    )?;
    if let Some(path) = &site.settings {
        disk::absolute(path)?;
        require(
            path.file_name().is_some_and(|n| n == "settings.json")
                && drive(path) == drive(&site.state),
            "settings path",
        )?;
        disjoint(path, &site.target())?;
        disjoint(path, &site.state)?;
        held.extend(disk::pin(
            path.parent().ok_or_else(|| bad("settings parent"))?,
        )?);
    }
    held.push(disk::lock(&site.state.join("publisher.lock"))?);
    Ok(held)
}
