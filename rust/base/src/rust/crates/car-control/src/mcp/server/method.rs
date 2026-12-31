//! The JSON-RPC methods are fixed. The tool names behind tools/call are supplied at runtime.
use super::super::tools::{object, resources, tools};
use super::{
    GENERIC_ERROR, INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, Out,
    PARSE_ERROR, Server,
};
use car_machine::json::{Map, Str, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Initialize,
    Ping,
    ToolsList,
    ResourcesList,
    ResourceTemplatesList,
    PromptsList,
    ResourcesRead,
    ToolsCall,
}

impl Method {
    pub const ALL: [Self; 8] = [
        Self::Initialize,
        Self::Ping,
        Self::ToolsList,
        Self::ResourcesList,
        Self::ResourceTemplatesList,
        Self::PromptsList,
        Self::ResourcesRead,
        Self::ToolsCall,
    ];
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.name() == name)
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Initialize => "initialize",
            Self::Ping => "ping",
            Self::ToolsList => "tools/list",
            Self::ResourcesList => "resources/list",
            Self::ResourceTemplatesList => "resources/templates/list",
            Self::PromptsList => "prompts/list",
            Self::ResourcesRead => "resources/read",
            Self::ToolsCall => "tools/call",
        }
    }
}

impl Server<'_> {
    pub(super) fn invoke(&mut self, method: Method, params: &Map) -> Out<Value> {
        match method {
            Method::Initialize => Ok(self.initialize(params)),
            Method::Ping => Ok(Value::Object(Map::new())),
            Method::ToolsList => {
                let plugged = self.plugged()?;
                let mut listed = tools();
                listed.extend(plugged);
                Ok(object([("tools", Value::Array(listed))]))
            }
            Method::ResourcesList => Ok(object([("resources", Value::Array(resources()))])),
            Method::ResourceTemplatesList => {
                Ok(object([("resourceTemplates", Value::Array(Vec::new()))]))
            }
            Method::PromptsList => Ok(object([("prompts", Value::Array(Vec::new()))])),
            Method::ResourcesRead => self.read_resource(params),
            Method::ToolsCall => self.call_tool(params),
        }
    }
}

pub enum RpcError {
    Parse,
    NotObject,
    InvalidRequest,
    MethodNotFound(Str),
    InvalidParams(Str),
    Internal,
}

impl RpcError {
    pub const fn code(&self) -> i64 {
        match self {
            Self::Parse => PARSE_ERROR,
            Self::NotObject | Self::InvalidRequest => INVALID_REQUEST,
            Self::MethodNotFound(_) => METHOD_NOT_FOUND,
            Self::InvalidParams(_) => INVALID_PARAMS,
            Self::Internal => INTERNAL_ERROR,
        }
    }
    pub fn into_value(self, id: Value) -> Value {
        let code = self.code();
        let message = match self {
            Self::Parse => Str::from("invalid JSON"),
            Self::NotObject => Str::from("message must be an object"),
            Self::InvalidRequest => Str::from("invalid JSON-RPC request"),
            Self::MethodNotFound(name) => {
                let mut message = b"unknown method: ".to_vec();
                message.extend_from_slice(name.as_bytes());
                Str::from_surrogatepass(message).unwrap_or_else(|| Str::from("unknown method: "))
            }
            Self::InvalidParams(what) => what,
            Self::Internal => Str::from(GENERIC_ERROR),
        };
        object([
            ("jsonrpc", Value::from("2.0")),
            ("id", id),
            (
                "error",
                object([
                    ("code", Value::from(code)),
                    ("message", Value::Str(message)),
                ]),
            ),
        ])
    }
}
