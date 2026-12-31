//! The mail client's own tests: its conversation, its times and what it refuses.

//! The time in all after STARTTLS and at QUIT (audit4 J2), as test_advanced_courier_mail_tls_time's server holds
//! it: a loopback server that answers at once but trickles one reply - the second EHLO or QUIT - a line every 0.1 s
//! for 6 s. Each case runs ten times: a cut that holds only most of the time (proxy5b step 0: the timer's shutdown
//! of a duplicated socket let the trickle run its whole 6 s in about one run of five) fails here.
use super::*;
use std::net::TcpListener;

fn serve(slow: &'static str) -> u16 {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in server.incoming().flatten() {
            std::thread::spawn(move || answer(client, slow));
        }
    });
    port
}

fn trickle(client: &mut TcpStream, code: u32) {
    let ends = Instant::now() + Duration::from_secs(6);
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
    let mut reader = BufReader::new(client.try_clone().unwrap());
    let mut tls = false;
    if slow == "refuse" {
        // a greeting that refuses: smtplib's SMTPConnectError, raised before it names this PC
        let _ = client.write_all(b"554 not here\r\n");
        std::thread::sleep(Duration::from_millis(200));
        return;
    }
    let _ = client.write_all(b"220 hello\r\n");
    if slow == "silent" {
        // the greeting, then nothing for 12 s - past smtplib's own timeout of 10 s a read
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

fn settings() -> car_machine::json::Value {
    car_machine::json::from_str(
        r#"{"host": "mail.example.invalid", "port": 587, "user": "example", "password": "example-password",
            "from": "example@example.invalid", "to": "example@example.invalid"}"#,
    )
    .unwrap()
}

fn mail_on(
    slow: &'static str,
) -> (
    Result<&'static str, crate::courier::http::Failure>,
    Duration,
) {
    let port = serve(slow);
    let wire = TcpWire::new("pc.example.test".into(), Some(port), Duration::from_secs(1));
    let started = Instant::now();
    let said = crate::courier::channels::mail(&settings(), "test", "words", &wire);
    (said, started.elapsed())
}

#[test]
fn a_reply_that_never_ends_after_starttls_is_cut_at_the_time_in_all() {
    for _ in 0..10 {
        let (said, took) = mail_on("ehlo_after_tls");
        assert_eq!(
            said.err()
                .and_then(|failure| failure.word().map(str::to_owned)),
            Some("timeout".to_owned())
        );
        assert!(took < Duration::from_secs(3), "{took:?}");
    }
}

/// A server that greets and then says nothing: the read waiting for EHLO's reply returns at the time in all, not
/// at its own timeout of 10 s (the timer's shutdown, which waited for that read, made it 10 s or more each time).
#[test]
fn a_read_that_waits_on_a_silent_server_returns_at_the_time_in_all() {
    for _ in 0..3 {
        let (said, took) = mail_on("silent");
        assert_eq!(
            said.err()
                .and_then(|failure| failure.word().map(str::to_owned)),
            Some("timeout".to_owned())
        );
        assert!(took < Duration::from_secs(3), "{took:?}");
    }
}

#[test]
fn a_quit_that_never_ends_is_cut_at_the_time_in_all() {
    for _ in 0..10 {
        let (said, took) = mail_on("quit");
        assert_eq!(said.ok(), Some("2xx"));
        assert!(took < Duration::from_secs(3), "{took:?}");
    }
}

/// The wire's `local_hostname` asked, counted: car-adv's TcpWire under it.
struct Named {
    inner: TcpWire,
    asked: std::sync::atomic::AtomicUsize,
}

impl Wire for Named {
    fn connect(&self, host: &str, port: u16, timeout: i64) -> std::io::Result<Box<dyn Stream>> {
        self.inner.connect(host, port, timeout)
    }
    fn secure(&self, stream: Box<dyn Stream>, host: &str) -> Result<Box<dyn Stream>, Handshake> {
        self.inner.secure(stream, host)
    }
    fn local_hostname(&self) -> String {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.local_hostname()
    }
}

fn named_on(slow: &'static str) -> (Result<&'static str, crate::courier::http::Failure>, usize) {
    let port = serve(slow);
    let wire = Named {
        inner: TcpWire::new("pc.example.test".into(), Some(port), Duration::from_secs(1)),
        asked: std::sync::atomic::AtomicUsize::new(0),
    };
    let said = crate::courier::channels::mail(&settings(), "test", "words", &wire);
    (said, wire.asked.load(std::sync::atomic::Ordering::SeqCst))
}

/// smtplib names this PC (`socket.getfqdn()`, slow on some networks) only once `connect` has read a 220: a
/// greeting that refuses asks no name (fails with the name read as the session is made, before the greeting).
#[test]
fn the_name_is_asked_only_after_the_greeting() {
    let (said, asked) = named_on("refuse");
    assert_eq!(
        said.err()
            .and_then(|failure| failure.word().map(str::to_owned)),
        Some("4xx".to_owned())
    );
    assert_eq!(asked, 0);
    let (said, asked) = named_on("quit");
    assert_eq!(said.ok(), Some("2xx"));
    assert!(asked >= 1, "{asked}");
}

/// Five addresses that never answer, each waiting as long as it is let: all of them end at the time in all, and an
/// address after them that would answer is not asked once it is up. One before it is up is still found.
#[test]
fn addresses_that_do_not_answer_end_at_the_time_in_all() {
    let addresses: Vec<std::net::SocketAddr> =
        (1..=5).map(|n| ([192, 0, 2, n], 465).into()).collect();
    let asked = std::sync::Mutex::new(Vec::new());
    let dead = |address: &std::net::SocketAddr, limit: Duration| -> std::io::Result<()> {
        asked.lock().unwrap().push((address.ip(), limit));
        std::thread::sleep(limit);
        Err(std::io::ErrorKind::TimedOut.into())
    };
    let whole = Instant::now() + Duration::from_millis(250);
    let limit = Duration::from_millis(100);
    assert!(first_connected(&addresses, limit, whole, &dead).is_err());
    let given: Vec<Duration> = asked
        .lock()
        .unwrap()
        .iter()
        .map(|(_, limit)| *limit)
        .collect();
    assert!((1..=3).contains(&given.len()), "{given:?}");
    assert!(given.iter().sum::<Duration>() <= Duration::from_millis(250));
    let third = |address: &std::net::SocketAddr, limit: Duration| {
        if address.ip().to_string().ends_with(".3") {
            return Ok(3);
        }
        dead(address, limit).map(|()| 0)
    };
    let whole = Instant::now() + Duration::from_secs(5);
    assert_eq!(
        first_connected(&addresses, Duration::from_millis(5), whole, &third).ok(),
        Some(3)
    );
    assert!(first_connected(&[], limit, whole, &dead).is_err());
}

/// A resolver that does not answer is left at the time in all; one that does is heard, its refusal too.
#[test]
fn a_resolver_that_does_not_answer_is_left_at_the_time_in_all() {
    let (let_go, held) = std::sync::mpsc::channel::<()>();
    let slow = resolved(Instant::now() + Duration::from_millis(100), move || {
        let _ = held.recv();
        Ok(Vec::new())
    });
    assert_eq!(slow.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
    drop(let_go);
    let later = Instant::now() + Duration::from_secs(30);
    let one: std::net::SocketAddr = ([192, 0, 2, 1], 465).into();
    assert_eq!(resolved(later, move || Ok(vec![one])).unwrap(), [one]);
    assert!(resolved(later, || Err(std::io::Error::other("no such host"))).is_err());
}

/// A feature line with a letter beyond ASCII inside its first five bytes is passed over as `smtplib` passes over it
/// (bug hunt CTL-04: it was a panic), and what follows is read.
#[test]
fn a_greeting_beyond_ascii_is_read_to_its_end() {
    let mut data = b"ehlo example.test\r\n".to_vec(); // the command, written over this
    data.extend_from_slice(b"250-mail.example.test\r\n250-X-A \xe9\r\n250-\xe9\xe9\xe9\r\n");
    data.extend_from_slice(b"250-AUTH=LOGIN\r\n250-auth PLAIN\r\n250 SIZE 1000\r\n");
    let mut session = Session {
        stream: BufReader::new(Box::new(std::io::Cursor::new(data))),
        local_hostname: "example.test".into(),
        esmtp: None,
        helo_done: false,
        challenges: 0,
    };
    assert_eq!(session.ehlo(), Ok(250));
    assert_eq!(session.has("size"), Some("1000"));
    assert_eq!(session.has("auth"), Some(" LOGIN PLAIN"));
}
