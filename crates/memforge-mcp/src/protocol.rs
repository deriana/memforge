//! The messages of the protocol, see <https://modelcontextprotocol.io>.

use memforge_core::CancellationToken;
use serde_json::{Map, Value, json};

use crate::tools::Tools;

/// Versions in which every request stands for itself.
const MODERN: [&str; 1] = ["2026-07-28"];

/// Versions that begin with `initialize`, the latest one first.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const UNSUPPORTED_VERSION: i32 = -32022;

/// How long a client may keep the list of tools. It never changes.
const TTL_MS: u64 = 3_600_000;

struct Fault {
    code: i32,
    message: String,
    data: Option<Value>,
}

fn fault(code: i32, message: impl Into<String>) -> Fault {
    Fault {
        code,
        message: message.into(),
        data: None,
    }
}

/// The answer to something that is not a message.
pub fn unreadable() -> Value {
    json!({
        "jsonrpc": "2.0",
        "error": { "code": PARSE_ERROR, "message": "the message is not JSON or too long" },
    })
}

fn server_info() -> Value {
    json!({ "name": "memforge", "version": env!("CARGO_PKG_VERSION") })
}

pub struct Protocol<'a> {
    tools: Tools<'a>,
    /// Whether the client began with `initialize`.
    initialized: bool,
}

impl<'a> Protocol<'a> {
    pub fn new(tools: Tools<'a>) -> Self {
        Self {
            tools,
            initialized: false,
        }
    }

    pub fn handle(&mut self, message: &Value, token: &CancellationToken) -> Value {
        let mut response = Map::new();
        response.insert("jsonrpc".into(), "2.0".into());
        let id = &message["id"];
        let has_id = id.is_string() || id.is_i64() || id.is_u64();
        if has_id {
            response.insert("id".into(), id.clone());
        }
        let result = match message["method"].as_str() {
            Some(method) if has_id && message["jsonrpc"] == "2.0" => {
                self.respond(method, &message["params"], token)
            }
            _ => Err(fault(INVALID_REQUEST, "this is not a request")),
        };
        match result {
            Ok(result) => response.insert("result".into(), result),
            Err(fault) => {
                let mut error = json!({ "code": fault.code, "message": fault.message });
                if let Some(data) = fault.data {
                    error["data"] = data;
                }
                response.insert("error".into(), error)
            }
        };
        response.into()
    }

    fn respond(
        &mut self,
        method: &str,
        params: &Value,
        token: &CancellationToken,
    ) -> Result<Value, Fault> {
        if method == "initialize" {
            self.initialized = true;
            let requested = params["protocolVersion"].as_str();
            let version = LEGACY
                .into_iter()
                .find(|version| Some(*version) == requested)
                .unwrap_or(LEGACY[0]);
            return Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": server_info(),
                "instructions": self.tools.instructions(),
            }));
        }
        let is_modern = self.check_version(&params["_meta"])?;
        let (mut result, can_be_kept) = match method {
            "tools/list" => (json!({ "tools": self.tools.list() }), true),
            "tools/call" => (self.call(params, token)?, false),
            "server/discover" if is_modern => (
                json!({
                    "supportedVersions": MODERN,
                    "capabilities": { "tools": {} },
                    "instructions": self.tools.instructions(),
                }),
                true,
            ),
            "ping" if !is_modern => (json!({}), false),
            _ => {
                return Err(fault(METHOD_NOT_FOUND, "there is no such method"));
            }
        };
        if is_modern {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": server_info() });
            if can_be_kept {
                result["ttlMs"] = TTL_MS.into();
                result["cacheScope"] = "private".into();
            }
        }
        Ok(result)
    }

    /// Whether the request uses a protocol without a handshake.
    fn check_version(&self, meta: &Value) -> Result<bool, Fault> {
        let Some(version) = meta.get(VERSION_KEY) else {
            if self.initialized {
                return Ok(false);
            }
            return Err(fault(
                INVALID_PARAMS,
                format!("`_meta` has to contain `{VERSION_KEY}`, unless `initialize` came first"),
            ));
        };
        let Some(version) = version.as_str() else {
            return Err(fault(INVALID_PARAMS, "the protocol version has to be text"));
        };
        if !MODERN.contains(&version) {
            return Err(Fault {
                data: Some(json!({ "supported": MODERN, "requested": version })),
                ..fault(UNSUPPORTED_VERSION, "Unsupported protocol version")
            });
        }
        if !meta[CAPABILITIES_KEY].is_object() {
            return Err(fault(
                INVALID_PARAMS,
                format!("`_meta` has to contain `{CAPABILITIES_KEY}`"),
            ));
        }
        Ok(true)
    }

    fn call(&mut self, params: &Value, token: &CancellationToken) -> Result<Value, Fault> {
        let Some(name) = params["name"].as_str() else {
            return Err(fault(INVALID_PARAMS, "the name of the tool is missing"));
        };
        let arguments = match &params["arguments"] {
            Value::Null => Map::new(),
            Value::Object(arguments) => arguments.clone(),
            _ => return Err(fault(INVALID_PARAMS, "the arguments have to be an object")),
        };
        let Some(result) = self.tools.call(name, arguments, token) else {
            let name = memforge_app::printable(name);
            return Err(fault(INVALID_PARAMS, format!("Unknown tool: {name}")));
        };
        // Errors of a tool are for the agent, which can then do better.
        let (text, is_error) = match result {
            Ok(value) => (value.to_string(), false),
            Err(error) => (memforge_app::printable(&error.to_string()), true),
        };
        Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
    }
}
