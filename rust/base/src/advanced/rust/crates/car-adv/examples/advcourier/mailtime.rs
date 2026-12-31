//! advcourier's `channels.mail_timed` (seat proxy5b): car-adv's `channels::mail` over its own TCP wire against a
//! loopback SMTP server of this process, as test_advanced_courier_mail_tls_time's server holds it - every reply at once
//! but one, trickled a line every 0.1 s for 6 s (the second EHLO after STARTTLS, or QUIT), or none at all after the
//! greeting (`silent`). STARTTLS is taken without TLS (a loopback wire is plain). The answer: what the call said, and
//! whether it ended inside 3 s - the time in all held. Nothing reaches the network: the server binds 127.0.0.1.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use car_adv_courier::courier::channels;
use car_adv_courier::courier::channels::smtp::TcpWire;
use car_adv_machine::jsonx::object;
use car_machine::json::Value;

use crate::util::{Out, arg, bad, float, text};

const TRICKLE_FOR: Duration = Duration::from_secs(6);

fn trickle(client: &mut TcpStream, code: u32) {
    let ends = Instant::now() + TRICKLE_FOR;
    while Instant::now() < ends {
        if client
            .write_all(format!("{code}-still answering\r\n").as_bytes())
            .is_err()
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn answer(mut client: TcpStream, slow: &str) {
    let Ok(copy) = client.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(copy);
    let mut tls = false;
    let _ = client.write_all(b"220 hello\r\n");
    if slow == "silent" {
        std::thread::sleep(Duration::from_secs(12));
        return;
    }
    loop {
        let mut line = Vec::new();
        if reader.read_until(b'\n', &mut line).unwrap_or(0) == 0 {
            return;
        }
        let verb = String::from_utf8_lossy(&line)
            .split(' ')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        let said: &[u8] = match verb.as_str() {
            "EHLO" | "HELO" => {
                if tls && slow == "ehlo_after_tls" {
                    trickle(&mut client, 250);
                }
                if tls {
                    b"250-hello\r\n250 AUTH PLAIN\r\n"
                } else {
                    b"250-hello\r\n250 STARTTLS\r\n"
                }
            }
            "STARTTLS" => {
                tls = true;
                b"220 go ahead\r\n"
            }
            "AUTH" => b"235 accepted\r\n",
            "MAIL" | "RCPT" => b"250 ok\r\n",
            "DATA" => {
                let _ = client.write_all(b"354 go on\r\n");
                loop {
                    let mut body = Vec::new();
                    if reader.read_until(b'\n', &mut body).unwrap_or(0) == 0 || body == b".\r\n" {
                        break;
                    }
                }
                b"250 queued\r\n"
            }
            "QUIT" => {
                if slow == "quit" {
                    trickle(&mut client, 221);
                }
                let _ = client.write_all(b"221 bye\r\n");
                return;
            }
            _ => b"250 ok\r\n",
        };
        if client.write_all(said).is_err() {
            return;
        }
    }
}

/// `channels.mail_timed(settings, slow, whole)`: {"said": "2xx" | {"failed": word}, "under": ended inside 3 s}.
pub fn mail_timed(args: &[Value]) -> Out {
    let settings = arg(args, 0)?.clone();
    let slow = text(arg(args, 1)?)?.to_owned();
    let whole = float(arg(args, 2)?)?;
    let server = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| bad())?;
    let port = server.local_addr().map_err(|_| bad())?.port();
    let serving = slow.clone();
    std::thread::spawn(move || {
        if let Some(client) = server.incoming().flatten().next() {
            answer(client, &serving);
        }
    });
    let started = Instant::now();
    let wire = TcpWire::new(
        "pc.example.test".into(),
        Some(port),
        Duration::from_secs_f64(whole.max(0.0)),
    );
    let said = match channels::mail(&settings, "test", "words", &wire) {
        Ok(word) => Value::from(word),
        Err(failure) => object([("failed", failure.word().map_or(Value::Null, Value::from))]),
    };
    Ok(object([
        ("said", said),
        (
            "under",
            Value::Bool(started.elapsed() < Duration::from_secs(3)),
        ),
    ]))
}
