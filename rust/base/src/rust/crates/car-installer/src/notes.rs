//! InstallerNotes: the verified version's section, simplified for the two pages.
pub fn section(log: &str, version: &str) -> Option<String> {
    if version.is_empty() {
        return None;
    }
    let heading = format!("## v{version}");
    let mut result = String::new();
    for line in log.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            if !result.is_empty() {
                break;
            }
            if line
                .strip_prefix(&heading)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
            {
                result.push_str(title);
            }
        } else if !result.is_empty() {
            result.push('\n');
            result.push_str(line)
        }
    }
    (!result.is_empty()).then(|| result.trim().to_owned())
}

fn link(line: &str) -> bool {
    line.starts_with('[') && line.ends_with(')') && line.find("](") == line.rfind("](")
}
pub fn plain(mut line: &str) -> String {
    if link(line) {
        return String::new();
    }
    let mut text = String::new();
    while let Some(ch) = line.chars().next() {
        line = &line[ch.len_utf8()..];
        match ch {
            '`' => {
                if let Some((code, rest)) = line.split_once('`') {
                    text.push_str(code);
                    line = rest
                }
            }
            '*' => {}
            '[' => {
                if let Some((label, tail)) = line.split_once("](")
                    && let Some((_, rest)) = tail.split_once(')')
                {
                    // The first ]( closed this label, so recursion is one level deep.
                    text.push_str(&plain(label));
                    line = rest
                } else {
                    text.push(ch)
                }
            }
            _ => text.push(ch),
        }
    }
    text.trim().to_owned()
}
#[derive(PartialEq, Clone, Copy)]
enum Block {
    Heading,
    Item,
    Paragraph,
}
fn item(s: &str) -> Option<&str> {
    if let Some(rest) = s.strip_prefix(['-', '*', '+']) {
        return rest.strip_prefix(' ');
    }
    let rest = s.trim_start_matches(|c: char| c.is_ascii_digit());
    (rest != s).then(|| rest.strip_prefix(". ")).flatten()
}
fn blocks(section: &str) -> Vec<(Block, String)> {
    use Block::*;
    let mut result = vec![];
    let mut kind = Paragraph;
    let mut words = String::new();
    let mut close = |k, mut_text: &mut String| {
        let s = plain(mut_text.trim());
        if !s.is_empty() {
            result.push((k, s))
        }
        mut_text.clear()
    };
    for raw in section.lines() {
        let line = raw.trim();
        let head = line.trim_start_matches('#');
        if line.is_empty() {
            close(kind, &mut words);
            kind = Paragraph
        } else if head != line && head.starts_with(' ') {
            close(kind, &mut words);
            words.push_str(head.trim());
            close(Heading, &mut words);
            kind = Paragraph
        } else if raw.len() - raw.trim_start().len() <= 3
            && let Some(content) = item(line)
        {
            close(kind, &mut words);
            kind = Item;
            words.push_str(content.trim());
        } else if !words.is_empty() || !link(line) {
            if !words.is_empty() {
                words.push(' ')
            }
            words.push_str(line);
        }
    }
    close(kind, &mut words);
    result
}
pub fn readable(section: &str) -> String {
    let mut text = String::new();
    let mut prev = None;
    for (kind, line) in blocks(section) {
        if prev.is_some() {
            text.push_str("\r\n");
            if kind != Block::Item || prev != Some(Block::Item) {
                text.push_str("\r\n")
            }
        }
        if kind == Block::Item {
            text.push_str("• ")
        }
        text.push_str(&line);
        prev = Some(kind);
    }
    text
}
fn cut(line: String) -> String {
    let mut units = 0;
    let mut space = None;
    for (i, c) in line.char_indices() {
        if c == ' ' && units > 80 {
            space = Some(i)
        }
        units += c.len_utf16();
        if units > 160 {
            return format!(
                "{}…",
                line[..space.unwrap_or(i)].trim_end_matches([',', ';', ':', ' '])
            );
        }
    }
    line
}
pub fn brief(section: &str, count: usize) -> String {
    blocks(section)
        .into_iter()
        .enumerate()
        .filter(|(i, (k, _))| *i == 0 || *k != Block::Heading)
        .take(count)
        .map(|(_, (_, line))| cut(line))
        .collect::<Vec<_>>()
        .join("\r\n")
}
