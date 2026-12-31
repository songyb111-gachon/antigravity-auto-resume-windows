//! Whether Windows' package manager calls a package of this user fine: `Package.Status().VerifyIsOK()`, the
//! `$_.Status -eq 'Ok'` of src/setup/rust/install.ps1's Get-CodexCli (v0.6.28-beta.2). A package that is modified,
//! tampered with, offline, being serviced, waiting for a remediation or a licence is not. Read only: nothing is opened,
//! started or changed.

use windows::Management::Deployment::PackageManager;
use windows::core::HSTRING;

/// Ignore resource helpers and coalesce aliases of the same executable.
/// Only the App id resolves different application images.
pub fn application_executable(xml: &str) -> Option<String> {
    use windows::Data::Xml::Dom::{XmlDocument, XmlElement, XmlLoadSettings};
    use windows::core::Interface;
    let settings = XmlLoadSettings::new().ok()?;
    settings.SetProhibitDtd(true).ok()?;
    settings.SetResolveExternals(false).ok()?;
    settings.SetMaxElementDepth(64).ok()?;
    let document = XmlDocument::new().ok()?;
    document
        .LoadXmlWithSettings(&HSTRING::from(xml), &settings)
        .ok()?;
    let ns = "http://schemas.microsoft.com/appx/manifest/foundation/windows10";
    let query = format!(
        "/*[local-name()='Package' and namespace-uri()='{ns}']\
         /*[local-name()='Applications' and namespace-uri()='{ns}']\
         /*[local-name()='Application' and namespace-uri()='{ns}']"
    );
    let entries = document.SelectNodes(&HSTRING::from(query.as_str())).ok()?;
    let count = entries.Length().ok()?;
    if count > 256 {
        return None;
    }
    let id_key = HSTRING::from("Id");
    let exe_key = HSTRING::from("Executable");
    let mut first = None;
    let mut app = None;
    let mut different = false;
    for index in 0..count {
        let entry = entries.Item(index).ok()?.cast::<XmlElement>().ok()?;
        let id = entry.GetAttribute(&id_key).ok()?;
        let path = entry
            .GetAttribute(&exe_key)
            .ok()?
            .to_string_lossy()
            .replace('/', "\\");
        if id.is_empty() || path.is_empty() {
            return None;
        }
        if path
            .split('\\')
            .any(|part| part.eq_ignore_ascii_case("resources"))
        {
            continue;
        }
        if id == "App" && app.replace(path.clone()).is_some() {
            return None;
        }
        let original = first.get_or_insert_with(|| path.clone());
        different |= !original.eq_ignore_ascii_case(&path);
    }
    if different { app } else { first }
}

/// The package of this user with this full name (`Name_Version_Arch_ResourceId_PublisherId`) is there and its status
/// is OK. False where Windows does not know it, will not say, or says anything else.
pub fn package_status_ok(full_name: &str) -> bool {
    if full_name.is_empty() {
        return false;
    }
    let Ok(manager) = PackageManager::new() else {
        return false;
    };
    // FindPackageForUser: an empty user means the user this process runs as - no other user's packages, and no
    // administrator needed.
    manager
        .FindPackageByUserSecurityIdPackageFullName(&HSTRING::new(), &HSTRING::from(full_name))
        .and_then(|package| package.Status())
        .and_then(|status| status.VerifyIsOK())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name no package of this PC has, and none at all: never fine (no package of this PC is asked by name).
    #[test]
    fn a_package_windows_does_not_know_is_not_fine() {
        assert!(!package_status_ok(""));
        assert!(!package_status_ok("Nobody.Here_1.0.0.0_x64__0000000000000"));
    }
}
