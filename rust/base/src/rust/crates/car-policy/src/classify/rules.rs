//! The first match wins. An explicit unknown blocks fallback to another source.
#[derive(Default)]
pub struct Facts<'a> {
    pub tag: Option<&'a str>,
    pub status: Option<i128>,
    pub flags: &'a [&'a str],
}

impl Facts<'_> {
    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains(&flag)
    }
}

pub type Codes = &'static [(&'static str, &'static str)];

pub fn lookup(codes: Codes, tag: &str) -> Option<&'static str> {
    codes
        .iter()
        .find(|(key, _)| *key == tag)
        .map(|(_, category)| *category)
}

pub enum Rule {
    Tags(Codes),
    Status(i128, i128, &'static str),
    When(fn(&Facts<'_>) -> bool, &'static str),
}

pub fn decide(rules: &[Rule], facts: &Facts<'_>) -> &'static str {
    for rule in rules {
        match rule {
            Rule::Tags(codes) => {
                if let Some(category) = facts.tag.and_then(|tag| lookup(codes, tag)) {
                    return category;
                }
            }
            Rule::Status(lo, hi, category)
                if facts.status.is_some_and(|s| (*lo..=*hi).contains(&s)) =>
            {
                return category;
            }
            Rule::When(test, category) if test(facts) => return category,
            _ => {}
        }
    }
    "unknown"
}
