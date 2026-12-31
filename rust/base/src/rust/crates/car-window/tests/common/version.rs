//! Read the linked version strings without executing the Dashboard.
use car_machine::json::{Value, from_str};

fn value(image: &[u8], key: &str) -> String {
    let name: Vec<_> = key
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let at = image
        .windows(name.len())
        .position(|s| s == name)
        .expect(key);
    // VS_VERSIONINFO string node: length, count of UTF-16 words, type, key,
    // padding to four bytes, then the value including its terminator.
    let word = |i| u16::from_le_bytes([image[i], image[i + 1]]) as usize;
    assert_eq!(word(at - 2), 1, "{key}");
    let count = word(at - 4);
    let start = (at + name.len()).next_multiple_of(4);
    let end = start + 2 * count;
    assert!(count > 0 && end <= at - 6 + word(at - 6));
    assert_eq!(word(end - 2), 0);
    String::from_utf16(
        &(start..end - 2)
            .step_by(2)
            .map(|i| word(i) as u16)
            .collect::<Vec<_>>(),
    )
    .unwrap()
}

pub fn check(image: &[u8], description: &str) {
    let Value::Object(manifest) =
        &from_str(include_str!("../../../../../../.codex-plugin/plugin.json")).unwrap()
    else {
        panic!()
    };
    let Value::Object(interface) = &manifest["interface"] else {
        panic!()
    };
    assert_eq!(value(image, "FileDescription"), description);
    assert_eq!(
        Value::from(value(image, "ProductName")),
        interface["displayName"]
    );
    assert_eq!(
        Value::from(value(image, "ProductVersion")),
        manifest["version"]
    );
    assert_eq!(
        value(image, "OriginalFilename"),
        "CodexAutoResumeSettings.exe"
    );
}
