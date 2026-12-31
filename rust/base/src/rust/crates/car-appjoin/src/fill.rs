//! A prepared act with the words put in. Every byte that leaves is made here, before the store is locked.

use car_machine::app::traits::{Act, Claim, Encoding, Piece, Place, Text, Variable};
use car_machine::json::{Options, Value, to_string};

/// What a hand carries out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filled {
    Start {
        program: String,
        arguments: Vec<String>,
        environment: Vec<Variable>,
        folder: String,
        home: Option<Variable>,
    },
    Write {
        to: Place,
        body: Vec<u8>,
    },
    Publish {
        file: String,
        answer_at: String,
        claim: Claim,
        body: Vec<u8>,
    },
    Reply(Vec<u8>),
}

/// The words of one send: the whole text, the marker alone, and the client's id where that is the proof.
pub(crate) struct Words<'a> {
    pub text: &'a str,
    pub marker: Option<&'a str>,
    pub client: Option<&'a str>,
}

impl Words<'_> {
    fn put(&self, pieces: &[Piece], encoding: Encoding) -> Option<String> {
        let spelled = |text: &str| match encoding {
            Encoding::Plain => Some(text.to_owned()),
            Encoding::JsonString => {
                let quoted = to_string(&Value::from(text), &Options::wire()).ok()?;
                let inside = quoted.strip_prefix('"')?.strip_suffix('"')?;
                Some(inside.to_owned())
            }
        };
        let mut out = String::new();
        for piece in pieces {
            match piece {
                Piece::Fixed(text) => out.push_str(text),
                Piece::Words => out.push_str(&spelled(self.text)?),
                Piece::Marker => out.push_str(&spelled(self.marker?)?),
                Piece::Client => out.push_str(&spelled(self.client?)?),
            }
        }
        Some(out)
    }

    fn body(&self, text: &Text) -> Option<Vec<u8>> {
        self.put(&text.pieces, text.encoding)
            .map(String::into_bytes)
    }

    /// `None`: it asks for something this send has not, or an argument would begin with a dash out of the words and be
    /// read as an option.
    pub(crate) fn fill(&self, act: &Act) -> Option<Filled> {
        Some(match act {
            Act::Start(start) => {
                let mut arguments = Vec::with_capacity(start.arguments.len());
                for pieces in &start.arguments {
                    let argument = self.put(pieces, Encoding::Plain)?;
                    let ours =
                        !matches!(pieces.first(), Some(Piece::Fixed(text)) if !text.is_empty());
                    if (ours && argument.starts_with('-')) || argument.contains('\0') {
                        return None;
                    }
                    arguments.push(argument);
                }
                Filled::Start {
                    program: start.program.clone(),
                    arguments,
                    environment: start.environment.clone(),
                    folder: start.folder.clone(),
                    home: start.home.clone(),
                }
            }
            Act::Write(write) => Filled::Write {
                to: write.to.clone(),
                body: self.body(&write.body)?,
            },
            Act::Publish(publish) => Filled::Publish {
                file: publish.file.clone(),
                answer_at: publish.answer_at.clone(),
                claim: publish.claim.clone(),
                body: self.body(&publish.body)?,
            },
            Act::Reply(text) => Filled::Reply(self.body(text)?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_machine::app::traits::{Publish, Start, Write};

    const WORDS: Words<'static> = Words {
        text: "say \"hi\"\nC:\\x",
        marker: Some("[m]"),
        client: None,
    };

    fn text(encoding: Encoding, pieces: Vec<Piece>) -> Text {
        Text { pieces, encoding }
    }

    fn fixed(text: &str) -> Piece {
        Piece::Fixed(text.to_owned())
    }

    #[test]
    fn words_are_spelled_as_the_body_needs_them() {
        let pieces = || {
            vec![
                fixed("{\"w\":\""),
                Piece::Words,
                fixed("\"}"),
                Piece::Marker,
            ]
        };
        let filled = |encoding| match WORDS.fill(&Act::Reply(text(encoding, pieces()))) {
            Some(Filled::Reply(body)) => String::from_utf8(body).ok(),
            _ => None,
        };
        let json = filled(Encoding::JsonString);
        assert_eq!(
            json.as_deref(),
            Some("{\"w\":\"say \\\"hi\\\"\\nC:\\\\x\"}[m]")
        );
        let plain = filled(Encoding::Plain);
        assert_eq!(plain.as_deref(), Some("{\"w\":\"say \"hi\"\nC:\\x\"}[m]"));
    }

    #[test]
    fn every_form_carries_its_own_places() {
        let body = || text(Encoding::Plain, vec![fixed("to "), Piece::Words]);
        let claim = Claim {
            make: "c".to_owned(),
            body: b"mine".to_vec(),
        };
        let publish = Act::Publish(Publish {
            file: "f".to_owned(),
            answer_at: "a".to_owned(),
            claim: claim.clone(),
            body: body(),
        });
        let words = b"to say \"hi\"\nC:\\x".to_vec();
        let wanted = Filled::Publish {
            file: "f".to_owned(),
            answer_at: "a".to_owned(),
            claim,
            body: words.clone(),
        };
        assert_eq!(WORDS.fill(&publish), Some(wanted));
        let to = Place::Helper(7);
        let write = Act::Write(Write {
            to: to.clone(),
            body: body(),
        });
        assert_eq!(WORDS.fill(&write), Some(Filled::Write { to, body: words }));
    }

    #[test]
    fn words_never_become_an_option_and_a_missing_proof_is_no_act() {
        let start = |arguments| {
            Act::Start(Start {
                program: "p".to_owned(),
                arguments,
                environment: Vec::new(),
                folder: "f".to_owned(),
                home: None,
            })
        };
        let dashed = Words {
            text: "--delete",
            ..WORDS
        };
        assert_eq!(dashed.fill(&start(vec![vec![Piece::Words]])), None);
        assert_eq!(
            dashed.fill(&start(vec![vec![fixed(""), Piece::Words]])),
            None
        );
        let own = start(vec![vec![fixed("--text="), Piece::Words]]);
        assert!(dashed.fill(&own).is_some());
        assert_eq!(WORDS.fill(&start(vec![vec![Piece::Client]])), None);
    }
}
