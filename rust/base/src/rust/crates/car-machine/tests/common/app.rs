//! The runner's one step made small: put the approved words, the marker and the id into their places. And times for a route that
//! has none yet.
use car_machine::app::spec::RouteSpec;
use car_machine::app::traits::{Encoding, Piece, Text};
use serde_json::Value;
use std::time::Duration;

/// The route with every time that nobody has measured made up. Only for tests: a product's own table leaves it unset, and the
/// route is then refused.
pub fn timed(route: RouteSpec) -> RouteSpec {
    let made_up = Some(Duration::from_secs(5));
    RouteSpec {
        look_age: route.look_age.or(made_up),
        reply_wait: route.reply_wait.or(made_up),
        time_left: route.time_left.or(made_up),
        ..route
    }
}

pub fn filled(text: &Text, words: &str, marker: &str, client: &str) -> String {
    let spelled = |put: &str| match text.encoding {
        Encoding::Plain => put.to_owned(),
        Encoding::JsonString => {
            let quoted = Value::from(put).to_string();
            quoted[1..quoted.len() - 1].to_owned()
        }
    };
    let piece = |piece: &Piece| match piece {
        Piece::Fixed(text) => text.clone(),
        Piece::Words => spelled(words),
        Piece::Marker => spelled(marker),
        Piece::Client => spelled(client),
    };
    text.pieces.iter().map(piece).collect()
}
