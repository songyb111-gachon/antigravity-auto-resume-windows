//! Full Unicode case folding matching Python's `str.casefold()` for project folder keys (`projects.normal_folder`).

/// Fold `text` using Unicode full case folding, matching Python 3's `str.casefold()`.
pub(crate) fn casefold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        if let Some(folded) = special(c) {
            out.push_str(folded);
            continue;
        }
        if let Some(folded) = cherokee(c) {
            out.push(folded);
            continue;
        }
        for lower in c.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

fn cherokee(c: char) -> Option<char> {
    let code = u32::from(c);
    if (0x13a0..=0x13f5).contains(&code) {
        Some(c)
    } else if (0x13f8..=0x13fd).contains(&code) {
        char::from_u32(code - 8)
    } else if (0xab70..=0xabbf).contains(&code) {
        char::from_u32(code - 0xab70 + 0x13a0)
    } else {
        None
    }
}

fn special(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{00b5}' => "\u{03bc}",
        '\u{00df}' | '\u{1e9e}' => "ss",
        '\u{0130}' => "i\u{0307}",
        '\u{0149}' => "\u{02bc}n",
        '\u{017f}' => "s",
        '\u{01f0}' => "j\u{030c}",
        '\u{0345}' | '\u{1fbe}' => "\u{03b9}",
        '\u{0390}' => "\u{03b9}\u{0308}\u{0301}",
        '\u{03b0}' => "\u{03c5}\u{0308}\u{0301}",
        '\u{03c2}' => "\u{03c3}",
        '\u{03d0}' => "\u{03b2}",
        '\u{03d1}' => "\u{03b8}",
        '\u{03d5}' => "\u{03c6}",
        '\u{03d6}' => "\u{03c0}",
        '\u{03f0}' => "\u{03ba}",
        '\u{03f1}' => "\u{03c1}",
        '\u{03f5}' => "\u{03b5}",
        '\u{0587}' => "\u{0565}\u{0582}",
        '\u{1c80}' => "\u{0432}",
        '\u{1c81}' => "\u{0434}",
        '\u{1c82}' => "\u{043e}",
        '\u{1c83}' => "\u{0441}",
        '\u{1c84}' | '\u{1c85}' => "\u{0442}",
        '\u{1c86}' => "\u{044a}",
        '\u{1c87}' => "\u{0463}",
        '\u{1c88}' => "\u{a64b}",
        '\u{1e96}' => "h\u{0331}",
        '\u{1e97}' => "t\u{0308}",
        '\u{1e98}' => "w\u{030a}",
        '\u{1e99}' => "y\u{030a}",
        '\u{1e9a}' => "a\u{02be}",
        '\u{1e9b}' => "\u{1e61}",
        '\u{1f50}' => "\u{03c5}\u{0313}",
        '\u{1f52}' => "\u{03c5}\u{0313}\u{0300}",
        '\u{1f54}' => "\u{03c5}\u{0313}\u{0301}",
        '\u{1f56}' => "\u{03c5}\u{0313}\u{0342}",
        '\u{1f80}' | '\u{1f88}' => "\u{1f00}\u{03b9}",
        '\u{1f81}' | '\u{1f89}' => "\u{1f01}\u{03b9}",
        '\u{1f82}' | '\u{1f8a}' => "\u{1f02}\u{03b9}",
        '\u{1f83}' | '\u{1f8b}' => "\u{1f03}\u{03b9}",
        '\u{1f84}' | '\u{1f8c}' => "\u{1f04}\u{03b9}",
        '\u{1f85}' | '\u{1f8d}' => "\u{1f05}\u{03b9}",
        '\u{1f86}' | '\u{1f8e}' => "\u{1f06}\u{03b9}",
        '\u{1f87}' | '\u{1f8f}' => "\u{1f07}\u{03b9}",
        '\u{1f90}' | '\u{1f98}' => "\u{1f20}\u{03b9}",
        '\u{1f91}' | '\u{1f99}' => "\u{1f21}\u{03b9}",
        '\u{1f92}' | '\u{1f9a}' => "\u{1f22}\u{03b9}",
        '\u{1f93}' | '\u{1f9b}' => "\u{1f23}\u{03b9}",
        '\u{1f94}' | '\u{1f9c}' => "\u{1f24}\u{03b9}",
        '\u{1f95}' | '\u{1f9d}' => "\u{1f25}\u{03b9}",
        '\u{1f96}' | '\u{1f9e}' => "\u{1f26}\u{03b9}",
        '\u{1f97}' | '\u{1f9f}' => "\u{1f27}\u{03b9}",
        '\u{1fa0}' | '\u{1fa8}' => "\u{1f60}\u{03b9}",
        '\u{1fa1}' | '\u{1fa9}' => "\u{1f61}\u{03b9}",
        '\u{1fa2}' | '\u{1faa}' => "\u{1f62}\u{03b9}",
        '\u{1fa3}' | '\u{1fab}' => "\u{1f63}\u{03b9}",
        '\u{1fa4}' | '\u{1fac}' => "\u{1f64}\u{03b9}",
        '\u{1fa5}' | '\u{1fad}' => "\u{1f65}\u{03b9}",
        '\u{1fa6}' | '\u{1fae}' => "\u{1f66}\u{03b9}",
        '\u{1fa7}' | '\u{1faf}' => "\u{1f67}\u{03b9}",
        '\u{1fb2}' => "\u{1f70}\u{03b9}",
        '\u{1fb3}' | '\u{1fbc}' => "\u{03b1}\u{03b9}",
        '\u{1fb4}' => "\u{03ac}\u{03b9}",
        '\u{1fb6}' => "\u{03b1}\u{0342}",
        '\u{1fb7}' => "\u{03b1}\u{0342}\u{03b9}",
        '\u{1fc2}' => "\u{1f74}\u{03b9}",
        '\u{1fc3}' | '\u{1fcc}' => "\u{03b7}\u{03b9}",
        '\u{1fc4}' => "\u{03ae}\u{03b9}",
        '\u{1fc6}' => "\u{03b7}\u{0342}",
        '\u{1fc7}' => "\u{03b7}\u{0342}\u{03b9}",
        '\u{1fd2}' => "\u{03b9}\u{0308}\u{0300}",
        '\u{1fd3}' => "\u{03b9}\u{0308}\u{0301}",
        '\u{1fd6}' => "\u{03b9}\u{0342}",
        '\u{1fd7}' => "\u{03b9}\u{0308}\u{0342}",
        '\u{1fe2}' => "\u{03c5}\u{0308}\u{0300}",
        '\u{1fe3}' => "\u{03c5}\u{0308}\u{0301}",
        '\u{1fe4}' => "\u{03c1}\u{0313}",
        '\u{1fe6}' => "\u{03c5}\u{0342}",
        '\u{1fe7}' => "\u{03c5}\u{0308}\u{0342}",
        '\u{1ff2}' => "\u{1f7c}\u{03b9}",
        '\u{1ff3}' | '\u{1ffc}' => "\u{03c9}\u{03b9}",
        '\u{1ff4}' => "\u{03ce}\u{03b9}",
        '\u{1ff6}' => "\u{03c9}\u{0342}",
        '\u{1ff7}' => "\u{03c9}\u{0342}\u{03b9}",
        '\u{fb00}' => "ff",
        '\u{fb01}' => "fi",
        '\u{fb02}' => "fl",
        '\u{fb03}' => "ffi",
        '\u{fb04}' => "ffl",
        '\u{fb05}' | '\u{fb06}' => "st",
        '\u{fb13}' => "\u{0574}\u{0576}",
        '\u{fb14}' => "\u{0574}\u{0565}",
        '\u{fb15}' => "\u{0574}\u{056b}",
        '\u{fb16}' => "\u{057e}\u{0576}",
        '\u{fb17}' => "\u{0574}\u{056d}",
        _ => return None,
    })
}
