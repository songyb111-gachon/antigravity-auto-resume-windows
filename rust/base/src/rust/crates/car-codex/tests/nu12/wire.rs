use super::*;
use std::io::Cursor;

#[test]
fn separate_allow_lists_before_any_write() {
    assert_eq!(
        READ_METHODS,
        [
            "thread/turns/list",
            "thread/items/list",
            "thread/queue/list"
        ]
    );
    #[derive(Clone, Default)]
    struct Pipe(Arc<Mutex<Vec<u8>>>);
    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let pipe = Pipe::default();
    let input = Arc::new(Input::default());
    input.serve(pipe.clone());
    let deadline = Instant::now() + Duration::from_secs(3);
    for method in PROTOCOL_METHODS.into_iter().chain(ROUTE_METHODS).chain([
        "thread/read",
        "thread/list",
        "thread/read ",
    ]) {
        let result = send(&input, 1, method, Value::Null, deadline);
        assert!(pipe.0.lock().unwrap().is_empty(), "{method}");
        assert_eq!(result, Err(Error::Adapter("protocol_method_not_allowed")));
    }
    for method in READ_METHODS {
        send(&input, 2, method, Value::Null, deadline).unwrap();
    }
    input.close();
    input.finish(JOIN_SECONDS);
    assert_eq!(pipe.0.lock().unwrap().split(|b| *b == b'\n').count(), 4);
}

#[test]
fn an_answer_waiting_after_the_deadline_is_late() {
    let (writer, answers) = sync_channel(1);
    let deadline = Instant::now();
    writer
        .send(
            loads(r#"{"id":2,"result":{"data":[],"nextCursor":null}}"#)
                .unwrap()
                .into_object()
                .unwrap(),
        )
        .unwrap();
    assert!(answer(&answers, 2, deadline).is_err());
}

#[test]
fn refusal_never_exposes_error_text() {
    let (writer, answers) = sync_channel(1);
    writer
        .send(
            loads(r#"{"id":2,"error":{"message":"private-iris-3793"}}"#)
                .unwrap()
                .into_object()
                .unwrap(),
        )
        .unwrap();
    let error = answer(&answers, 2, Instant::now() + Duration::from_secs(1)).unwrap_err();
    assert!(!format!("{error:?} {error}").contains("private-iris-3793"));
}

fn first(line: &[u8]) -> std::io::Result<Message> {
    frame(&mut Cursor::new(line)).map(Message::Value)
}

#[test]
fn half_a_line_cannot_answer() {
    assert!(first(br#"{"id":2,"result":{"data":[]"#).is_err());
}

#[test]
fn even_a_complete_object_needs_a_newline() {
    let line = br#"{"id":2,"result":{"data":[],"nextCursor":null}}"#;
    assert!(first(&[&line[..], b"\r\n"].concat()).is_ok());
    assert!(first(line).is_err());
}

#[test]
fn a_line_over_limit_cannot_answer_or_log_anything() {
    let line = format!(
        "{{\"method\":\"private\",\"data\":\"{}\"}}\n",
        "x".repeat(READ_BYTES)
    );
    assert!(first(line.as_bytes()).is_err());
}

#[test]
fn invalid_utf8_cannot_hide_a_marker() {
    assert!(first(b"{\"id\":2,\"result\":\"\xff\"}\n").is_err());
}
#[test]
fn a_bounded_large_read_page_is_delivered_whole() {
    let mut line = b"{\"id\":2,\"result\":{\"data\":[]}}".to_vec();
    line.resize(8 * 1024 * 1024 - 1, b' ');
    line.push(b'\n');
    assert!(matches!(first(&line), Ok(Message::Value(_))));
    line.insert(0, b' ');
    assert!(first(&line).is_err());
}

#[test]
fn a_large_frame_leaves_no_page_sized_buffer_on_the_idle_helper() {
    let mut line = b"{\"id\":2,\"result\":{}}".to_vec();
    line.resize(READ_BYTES - 1, b' ');
    line.extend_from_slice(b"\n{\"id\":3,\"result\":{}}\n");
    let mut input = pages(Cursor::new(&line));
    assert_eq!(frame(&mut input).unwrap()["id"], Value::from(2));
    assert!(input.capacity() <= 64 * 1024);
    assert_eq!(frame(&mut input).unwrap()["id"], Value::from(3));
}
