//! Parse JSON with comments. Splice only our member tokens and one separator.
use super::*;
use std::ops::Range;

struct Node {
    span: Range<usize>,
    fields: Option<BTreeMap<String, Member>>,
}
struct Member {
    key: Range<usize>,
    colon: usize,
    value: Node,
    left: Option<usize>,
    right: Option<usize>,
}
struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    count: usize,
}
impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn advance(&mut self) {
        self.pos = self.pos.saturating_add(1);
    }
    fn eat(&mut self, b: u8) -> bool {
        if self.peek() == Some(b) {
            self.advance();
            true
        } else {
            false
        }
    }
    fn skip(&mut self) -> Result<()> {
        loop {
            while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                self.advance();
            }
            if !self.eat(b'/') {
                return Ok(());
            }
            if self.eat(b'/') {
                while !matches!(self.peek(), None | Some(b'\r' | b'\n')) {
                    self.advance();
                }
            } else {
                require(self.eat(b'*'), "invalid comment")?;
                loop {
                    require(self.peek().is_some(), "unclosed comment")?;
                    if self.eat(b'*') {
                        if self.eat(b'/') {
                            break;
                        }
                    } else {
                        self.advance();
                    }
                }
            }
        }
    }
    fn string(&mut self) -> Result<String> {
        let at = self.pos;
        require(self.eat(b'"'), "missing string")?;
        while !self.eat(b'"') {
            self.eat(b'\\');
            require(self.peek().is_some(), "unclosed string")?;
            self.advance();
        }
        decode(
            self.bytes
                .get(at..self.pos)
                .ok_or_else(|| bad("string range"))?,
        )
    }
    fn node(&mut self, depth: u8) -> Result<Node> {
        self.count = self.count.saturating_add(1);
        require(depth < 32 && self.count <= 16384, "JSON limit")?;
        self.skip()?;
        let start = self.pos;
        let mut fields = None;
        if self.eat(b'{') {
            let mut map = BTreeMap::new();
            let mut left = None;
            self.skip()?;
            while !self.eat(b'}') {
                let at = self.pos;
                let name = self.string()?;
                let key = at..self.pos;
                self.skip()?;
                let colon = self.pos;
                require(self.eat(b':'), "missing colon")?;
                let value = self.node(depth.saturating_add(1))?;
                self.skip()?;
                let sep = self.pos;
                let right = self.eat(b',').then_some(sep);
                let m = Member {
                    key,
                    colon,
                    value,
                    left,
                    right,
                };
                require(map.insert(name, m).is_none(), "duplicate JSON key")?;
                if right.is_none() {
                    require(self.eat(b'}'), "missing object separator")?;
                    break;
                }
                left = right;
                self.skip()?;
            }
            fields = Some(map);
        } else if self.eat(b'[') {
            self.skip()?;
            while !self.eat(b']') {
                self.node(depth.saturating_add(1))?;
                self.skip()?;
                if self.eat(b']') {
                    break;
                }
                require(self.eat(b','), "missing array separator")?;
                self.skip()?;
            }
        } else if self.peek() == Some(b'"') {
            self.string()?;
        } else {
            require(
                matches!(self.peek(), Some(b't' | b'f' | b'n' | b'-' | b'0'..=b'9')),
                "invalid value",
            )?;
            while !matches!(
                self.peek(),
                None | Some(b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']' | b'/')
            ) {
                self.advance();
            }
            let _: serde_json::Value = decode(
                self.bytes
                    .get(start..self.pos)
                    .ok_or_else(|| bad("scalar range"))?,
            )?;
        }
        Ok(Node {
            span: start..self.pos,
            fields,
        })
    }
}

fn parse(data: &[u8]) -> Result<Node> {
    require(
        std::str::from_utf8(data).is_ok() && data.len() <= disk::LIMIT,
        "invalid JSON input",
    )?;
    let pos = if data.starts_with(&[239, 187, 191]) {
        3
    } else {
        0
    };
    let mut p = Parser {
        bytes: data,
        pos,
        count: 0,
    };
    let root = p.node(0)?;
    p.skip()?;
    require(
        p.pos == data.len() && root.fields.is_some(),
        "expected one object",
    )?;
    Ok(root)
}

pub fn object(data: &[u8]) -> Result<serde_json::Value> {
    parse(data)?;
    decode(data)
}

fn insert(data: &mut Vec<u8>, parent: &Node, mut member: String) -> Result<()> {
    let obj = parent
        .fields
        .as_ref()
        .ok_or_else(|| bad("expected settings object"))?;
    if !obj.is_empty() {
        member.push(',');
    }
    let at = parent.span.start.saturating_add(1);
    require(at <= data.len(), "insert range")?;
    data.splice(at..at, member.bytes());
    Ok(())
}

fn erase(data: &mut Vec<u8>, member: &Member) {
    let sep = member.right.or(member.left);
    let mut i = 0;
    data.retain(|_| {
        let keep = !member.key.contains(&i)
            && i != member.colon
            && !member.value.span.contains(&i)
            && Some(i) != sep;
        i = i.saturating_add(1);
        keep
    });
}

const GROUP: &str = "enabledPlugins";
/// A freshly created group can be removed only while it still has our exact spelling.
pub fn edit(
    mut data: Vec<u8>,
    key: &str,
    owned: Option<bool>,
    install: bool,
) -> Result<(Vec<u8>, bool)> {
    let root = parse(&data)?;
    let pair = format!("\"{key}\":true");
    let group_text = format!("\"{GROUP}\":{{{pair}}}");
    let mut created = owned == Some(true);
    if let Some(group) = root.fields.as_ref().and_then(|m| m.get(GROUP)) {
        let obj = group
            .value
            .fields
            .as_ref()
            .ok_or_else(|| bad("enabledPlugins type"))?;
        if let Some(member) = obj.get(key) {
            let ours = owned.is_some() && data.get(member.value.span.clone()) == Some(b"true");
            if install {
                require(ours, "foreign or disabled plugin setting")?;
            } else if ours {
                if created
                    && data.get(group.key.start..group.value.span.end)
                        == Some(group_text.as_bytes())
                {
                    erase(&mut data, group);
                } else {
                    erase(&mut data, member);
                }
            }
        } else if install {
            require(owned.is_none(), "user removed plugin setting")?;
            insert(&mut data, &group.value, pair)?;
        }
    } else if install {
        require(owned.is_none(), "user removed enabledPlugins")?;
        insert(&mut data, &root, group_text)?;
        created = true;
    }
    parse(&data)?;
    Ok((data, created))
}
