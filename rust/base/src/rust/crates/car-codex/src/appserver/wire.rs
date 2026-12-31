//! Typed views over the existing bounded JSON reader. In particular null error
//! and absent error are different, and the RPC id is never coerced.
use super::*;
use car_machine::lax::{Fault, Lax};

pub(super) struct InitializeReply {
    home: Option<Lax<Str>>,
    platform: Option<Lax<Str>>,
}

impl InitializeReply {
    pub(super) fn decode(value: &Value) -> Result<Self> {
        let Value::Object(reply) = value else {
            return Err(Error::Adapter("protocol_home_mismatch"));
        };
        Ok(Self {
            home: reply.get("codexHome").cloned().map(Lax::decode),
            platform: reply.get("platformOs").cloned().map(Lax::decode),
        })
    }

    pub(super) fn home(&self) -> Result<String> {
        let Some(home) = &self.home else {
            return Ok(String::new());
        };
        let text = home
            .require(|_| Fault::from_class("TypeError"))
            .map_err(|fault| Error::Python(fault.class()))?;
        Ok(String::from_utf8_lossy(text.as_bytes()).into_owned())
    }

    pub(super) fn windows(&self) -> bool {
        self.platform
            .as_ref()
            .and_then(Lax::typed)
            .and_then(Str::as_str)
            == Some("windows")
    }
}

pub(super) struct RpcError {
    pub code: Lax<i64>,
    pub message: Lax<Str>,
}

impl RpcError {
    pub(super) fn decode(error: &Value) -> Option<Self> {
        let Value::Object(fields) = error else {
            return None;
        };
        Some(Self {
            code: Lax::decode(fields.get("code").cloned().unwrap_or(Value::Null)),
            message: Lax::decode(fields.get("message").cloned().unwrap_or(Value::Null)),
        })
    }
}

pub(super) struct RpcAnswer(pub Map);

impl RpcAnswer {
    pub(super) fn matches(&self, id: &Value) -> bool {
        pyval::eq(self.0.get("id").unwrap_or(&car_machine::json::NULL), id)
    }

    pub(super) fn result(mut self) -> std::result::Result<Value, Value> {
        if let Some(error) = self.0.shift_remove("error") {
            return Err(error);
        }
        Ok(self.0.shift_remove("result").unwrap_or(Value::Null))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn odd_home_is_not_missing() {
        let value = object(vec![("codexHome", Value::Null)]);
        let reply = InitializeReply::decode(&value).unwrap();
        assert!(matches!(reply.home(), Err(Error::Python(_))));
        assert_eq!(reply.home.unwrap().to_value(), Value::Null);
        assert_eq!(
            InitializeReply::decode(&Value::Object(Map::new()))
                .unwrap()
                .home()
                .unwrap(),
            ""
        );
    }
    #[test]
    fn rpc_keeps_odd_ids_unknown_keys_and_explicit_null_errors() {
        let raw = car_machine::json::from_str(
            r#"{"other":[],"id":[2],"result":{"b":1,"a":0},"error":null}"#,
        )
        .unwrap();
        let answer = RpcAnswer(raw.clone().into_object().unwrap());
        assert!(answer.matches(&Value::Array(vec![Value::from(2)])));
        assert_eq!(Value::Object(answer.0.clone()), raw);
        assert_eq!(answer.result(), Err(Value::Null));
    }
}
