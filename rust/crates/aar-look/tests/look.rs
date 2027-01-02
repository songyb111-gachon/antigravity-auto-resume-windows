//! Byte-exact comparison of `aar-look` tokens and rendered mark pixels against Python (`golden/export_look.py`).
//! Pure `std`: carries its own minimal JSON reader and SHA-256 so `aar-look` needs no dependencies.

use aar_look::{mark, tokens};
mod reference;
use aar_look::{
    BRAND, Design, EDITION_INK, ICO_SIZES, ICON_ACCENT, ICON_BOTTOM, ICON_MARK, ICON_RIM,
    ICON_RING_STOPS, ICON_TOP, IconState, LOGO_RIM, LOGO_SIZE, RAMP, Samples, TASKBAR_SIZES,
    TRAY_FINE, TRAY_SIZES, Theme, icon_head_colour, icon_ring_colour, icon_samples, icon_tile_rim,
    palette, rgb, token,
};
use reference::{IconFrames, icon_level_colour, icon_position_angle, icon_render, tray_frame};

// ------------------------------------------------------------------ minimal SHA-256 (std only)

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_hex(data: &[u8]) -> String {
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&(data.len() as u64).wrapping_mul(8).to_be_bytes());
    let mut state = [
        0x6a09e667u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
    ];
    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let at = i * 4;
            *word = u32::from_be_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (word, k) in w.into_iter().zip(K) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add((e & f) ^ (!e & g))
                .wrapping_add(k)
                .wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

// ------------------------------------------------------------------ minimal JSON parser (std only)

#[derive(Debug)]
enum Json {
    Null,
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> &Json {
        match self {
            Json::Obj(items) => items
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v)
                .unwrap_or_else(|| panic!("missing key {key}")),
            _ => panic!("not an object"),
        }
    }

    fn as_str(&self) -> &str {
        match self {
            Json::Str(s) => s,
            _ => panic!("expected string, got {self:?}"),
        }
    }

    fn as_f64(&self) -> f64 {
        match self {
            Json::Num(n) => *n,
            _ => panic!("expected number, got {self:?}"),
        }
    }

    fn as_i64(&self) -> i64 {
        self.as_f64() as i64
    }

    fn as_arr(&self) -> &[Json] {
        match self {
            Json::Arr(items) => items,
            _ => panic!("expected array, got {self:?}"),
        }
    }

    fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self
            .bytes
            .get(self.pos)
            .is_some_and(|b| b.is_ascii_whitespace())
        {
            self.pos += 1;
        }
    }

    fn parse(&mut self) -> Json {
        self.skip_ws();
        match self.bytes[self.pos] {
            b'"' => Json::Str(self.parse_str()),
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                self.skip_ws();
                if self.bytes[self.pos] == b']' {
                    self.pos += 1;
                    return Json::Arr(items);
                }
                loop {
                    items.push(self.parse());
                    self.skip_ws();
                    match self.bytes[self.pos] {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            break;
                        }
                        other => panic!("unexpected byte {other}"),
                    }
                }
                Json::Arr(items)
            }
            b'{' => {
                self.pos += 1;
                let mut items = Vec::new();
                self.skip_ws();
                if self.bytes[self.pos] == b'}' {
                    self.pos += 1;
                    return Json::Obj(items);
                }
                loop {
                    self.skip_ws();
                    let key = self.parse_str();
                    self.skip_ws();
                    assert_eq!(self.bytes[self.pos], b':');
                    self.pos += 1;
                    let value = self.parse();
                    items.push((key, value));
                    self.skip_ws();
                    match self.bytes[self.pos] {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            break;
                        }
                        other => panic!("unexpected byte {other}"),
                    }
                }
                Json::Obj(items)
            }
            b'n' => {
                assert_eq!(&self.bytes[self.pos..self.pos + 4], b"null");
                self.pos += 4;
                Json::Null
            }
            _ => {
                let start = self.pos;
                while self.bytes.get(self.pos).is_some_and(|b| {
                    b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E')
                }) {
                    self.pos += 1;
                }
                let text = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap();
                Json::Num(text.parse().unwrap())
            }
        }
    }

    fn parse_str(&mut self) -> String {
        assert_eq!(self.bytes[self.pos], b'"');
        self.pos += 1;
        let mut out = String::new();
        while self.bytes[self.pos] != b'"' {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'\\' {
                let esc = self.bytes[self.pos];
                self.pos += 1;
                out.push(esc as char);
            } else {
                out.push(b as char);
            }
        }
        self.pos += 1;
        out
    }
}

fn load_golden() -> Json {
    let text = include_str!("golden/look.json");
    let mut parser = Parser {
        bytes: text.as_bytes(),
        pos: 0,
    };
    parser.parse()
}

fn state_from_str(name: &str) -> IconState {
    match name {
        "watching" => IconState::Watching,
        "recovering" => IconState::Recovering,
        "idle" => IconState::Idle,
        "attention" => IconState::Attention,
        "failed" => IconState::Failed,
        other => panic!("unknown icon state {other}"),
    }
}

// ------------------------------------------------------------------ golden tests

#[test]
fn tokens_match_python_exactly() {
    let golden = load_golden();
    assert_eq!(BRAND, golden.get("brand").as_str());
    let ramp: Vec<&str> = golden
        .get("ramp")
        .as_arr()
        .iter()
        .map(Json::as_str)
        .collect();
    assert_eq!(RAMP.as_slice(), ramp.as_slice());

    let edition: Vec<(&str, &str)> = golden
        .get("edition_ink")
        .as_arr()
        .iter()
        .map(|pair| (pair.as_arr()[0].as_str(), pair.as_arr()[1].as_str()))
        .collect();
    assert_eq!(EDITION_INK.as_slice(), edition.as_slice());

    let icon_colours = golden.get("icon_colours");
    assert_eq!(ICON_TOP, icon_colours.get("top").as_str());
    assert_eq!(ICON_BOTTOM, icon_colours.get("bottom").as_str());
    assert_eq!(ICON_RIM, icon_colours.get("rim").as_str());
    assert_eq!(ICON_MARK, icon_colours.get("mark").as_str());
    assert_eq!(ICON_ACCENT, icon_colours.get("accent").as_str());

    let stops = golden.get("ring_stops").as_arr();
    assert_eq!(ICON_RING_STOPS.len(), stops.len());
    for ((pos, colour), expected) in ICON_RING_STOPS.iter().zip(stops) {
        assert_eq!(*pos, expected.as_arr()[0].as_f64());
        assert_eq!(*colour, expected.as_arr()[1].as_str());
    }

    let palettes = golden.get("palettes");
    let mut token_count = 0usize;
    for design in Design::ALL {
        for theme in Theme::ALL {
            let key = format!("{}_{}", design.as_str(), theme.as_str());
            let expected: Vec<(&str, &str)> = palettes
                .get(&key)
                .as_arr()
                .iter()
                .map(|pair| (pair.as_arr()[0].as_str(), pair.as_arr()[1].as_str()))
                .collect();
            let got = palette(theme, design);
            assert_eq!(got.as_slice(), expected.as_slice(), "palette {key}");
            for &(name, value) in &expected {
                assert_eq!(token(theme, design, name), Some(value), "{key}.{name}");
            }
            token_count += got.len();
        }
    }
    assert_eq!(token_count, 6 * 23);
    assert_eq!(rgb("#0151CE"), Some([1, 81, 206]));
    assert_eq!(rgb("#bad"), None);
}

#[test]
fn ring_colours_match_python_exactly() {
    let golden = load_golden();
    let samples = golden.get("ring_samples").as_arr();
    for sample in samples {
        let angle = sample.get("angle").as_f64();
        let expected: [u8; 3] = [
            sample.get("rgb").as_arr()[0].as_i64() as u8,
            sample.get("rgb").as_arr()[1].as_i64() as u8,
            sample.get("rgb").as_arr()[2].as_i64() as u8,
        ];
        assert_eq!(icon_ring_colour(angle), expected, "angle {angle}");
    }
    assert_eq!(icon_tile_rim(16), 0.045);
    assert_eq!(icon_tile_rim(31), 0.045);
    assert_eq!(icon_tile_rim(32), 0.025);
    assert_eq!(icon_tile_rim(63), 0.025);
    assert_eq!(icon_tile_rim(64), 0.015);
    assert_eq!(icon_tile_rim(512), 0.015);
}

#[test]
fn static_icon_and_logo_renders_match_python_byte_for_byte() {
    let golden = load_golden();
    let renders = golden.get("static_renders").as_arr();
    let sizes = |name: &str| -> Vec<i64> {
        let list = golden.get("sizes").get(name).as_arr();
        list.iter().map(|size| size.as_i64()).collect()
    };
    assert_eq!(sizes("ico"), ICO_SIZES);
    assert_eq!(sizes("tray"), TRAY_SIZES);
    assert_eq!(sizes("taskbar"), TASKBAR_SIZES);
    assert_eq!(golden.get("tray_fine").as_i64(), TRAY_FINE);
    assert_eq!(renders.len(), ICO_SIZES.len() + 2);
    for entry in renders {
        let size = entry.get("size").as_i64();
        let rim = entry.get("rim").as_f64();
        let expected_bytes = entry.get("bytes").as_i64() as usize;
        let expected_digest = entry.get("sha256").as_str();
        let pixels = icon_render(size, rim).expect("valid render");
        assert_eq!(pixels.len(), expected_bytes, "size={size} rim={rim}");
        assert_eq!(
            sha256_hex(&pixels),
            expected_digest,
            "byte mismatch for size={size} rim={rim}"
        );
    }
    // Dark logo rim differs visibly from light logo rim at 512 px.
    let light_logo = icon_render(LOGO_SIZE, 0.0).unwrap();
    let dark_logo = icon_render(LOGO_SIZE, LOGO_RIM).unwrap();
    assert_ne!(sha256_hex(&light_logo), sha256_hex(&dark_logo));
}

#[test]
fn tray_and_taskbar_frames_match_python_byte_for_byte() {
    let golden = load_golden();
    let cases = golden.get("frame_cases").as_arr();
    let mut composed_count = 0usize;
    for case in cases {
        let size = case.get("size").as_i64();
        let fine = case.get("fine").as_i64();
        let body_json = case.get("body");
        let body = if body_json.is_null() {
            None
        } else {
            let pair = body_json.as_arr();
            Some((pair[0].as_str(), pair[1].as_str()))
        };
        let frames = IconFrames::new(size, fine, body).expect("valid IconFrames");
        assert_eq!(
            sha256_hex(&frames.ground),
            case.get("ground_sha256").as_str(),
            "ground mismatch size={size} fine={fine} body={body:?}"
        );
        for item in case.get("frames").as_arr() {
            let state = state_from_str(item.get("state").as_str());
            let pos = item.get("pos").as_i64();
            let level = item.get("level").as_i64();
            let angle = icon_position_angle(pos, fine).unwrap();
            let head = icon_level_colour(icon_head_colour(state, Some(angle)), level);
            let expected_head: [u8; 3] = [
                item.get("head").as_arr()[0].as_i64() as u8,
                item.get("head").as_arr()[1].as_i64() as u8,
                item.get("head").as_arr()[2].as_i64() as u8,
            ];
            assert_eq!(
                head, expected_head,
                "head colour size={size} state={state:?} pos={pos} level={level}"
            );
            let pixels = tray_frame(&frames, state, pos, level).unwrap();
            assert_eq!(
                sha256_hex(&pixels),
                item.get("sha256").as_str(),
                "frame mismatch size={size} fine={fine} state={state:?} pos={pos} level={level}"
            );
            composed_count += 1;
        }
    }
    println!(
        "aar-look: {} frame tables, {} composed frames verified byte for byte",
        cases.len(),
        composed_count
    );
}

#[test]
fn invalid_inputs_return_none_without_panicking() {
    assert!(icon_render(0, 0.0).is_none());
    assert!(icon_render(-16, 0.0).is_none());
    assert!(icon_render(16, -0.01).is_none());
    assert!(icon_render(16, f64::NAN).is_none());
    assert!(icon_samples(i64::MAX / 4, &Samples::default()).is_none());
    assert!(icon_position_angle(0, 0).is_none());
    assert!(IconFrames::new(0, 1, None).is_none());
    assert!(IconFrames::new(16, 0, None).is_none());
    assert!(
        icon_samples(
            16,
            &Samples {
                bounds: Some([0, 0, 20, 16]),
                ..Samples::default()
            }
        )
        .is_none()
    );
}
