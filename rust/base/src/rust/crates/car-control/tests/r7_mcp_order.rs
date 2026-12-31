mod twin_common;

use car_control::mcp::server::Server;
use car_machine::compat::loads as from_str;
use car_machine::json::Value;

#[test]
fn validation_precedes_notification_then_params_then_method_lookup() {
    let made = twin_common::made("r7-mcp");
    let mut server = Server::new(&made.control);
    for (request, id, code, message) in [
        (
            r#"{"id":7,"method":"?","params":[]}"#,
            "7",
            -32600,
            "invalid JSON-RPC request",
        ),
        (
            r#"{"jsonrpc":"2.0","method":1,"params":[]}"#,
            "null",
            -32600,
            "invalid JSON-RPC request",
        ),
        (
            r#"{"jsonrpc":"2.0","id":false,"method":"?","params":[]}"#,
            "null",
            -32600,
            "invalid JSON-RPC request",
        ),
        (r#"{"jsonrpc":"2.0","method":"?","params":[]}"#, "", 0, ""),
        (
            r#"{"jsonrpc":"2.0","id":null,"method":"?","params":[]}"#,
            "null",
            -32602,
            "params must be an object",
        ),
        (
            r#"{"jsonrpc":"2.0","id":3,"method":"?","params":{}}"#,
            "3",
            -32601,
            "unknown method: ?",
        ),
        (
            r#"{"jsonrpc":"2.0","id":4,"method":"\ud800"}"#,
            "4",
            -32601,
            r"unknown method: \ud800",
        ),
    ] {
        let Value::Object(map) = &from_str(request).unwrap() else {
            unreachable!()
        };
        let expected = (!id.is_empty()).then(|| {
            from_str(&format!(
                r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":{code},"message":"{message}"}}}}"#
            ))
            .unwrap()
        });
        assert_eq!(server.handle(map), expected, "{request}");
    }
}
