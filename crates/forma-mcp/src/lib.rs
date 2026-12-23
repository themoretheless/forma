pub mod bridge;
pub mod cli;
pub mod code_mode;
pub mod opencli;
pub mod protocol;
pub mod snapshot;

use bridge::Bridge;
use forma::mcp::McpApp;
use serde_json::{Value, json};
use std::fmt;
use std::io::{self, BufRead, Write};
use std::path::Path;

const LANGUAGE_URI: &str = "forma://language";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServerMode {
    #[default]
    Code,
    LegacyTools,
}

impl ServerMode {
    pub fn from_str_value(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "code" | "codemode" | "code-mode" => Some(Self::Code),
            "tools" | "legacy" | "legacy-tools" | "all" | "all-tools" => Some(Self::LegacyTools),
            _ => None,
        }
    }

    pub fn from_environment() -> Self {
        std::env::var("FORMA_MCP_MODE")
            .ok()
            .and_then(|value| Self::from_str_value(&value))
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    UnknownTool(String),
    Execution(String),
}

impl ToolError {
    pub fn into_message(self) -> String {
        match self {
            Self::UnknownTool(name) => format!("Unknown tool: {name}"),
            Self::Execution(message) => message,
        }
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTool(name) => write!(f, "Unknown tool: {name}"),
            Self::Execution(message) => f.write_str(message),
        }
    }
}

#[derive(Debug)]
pub struct McpServer {
    pub bridge: Bridge,
    pub app: McpApp,
    pub mode: ServerMode,
}

impl McpServer {
    pub fn new(bridge: Bridge, app: McpApp) -> Self {
        Self::with_mode(bridge, app, ServerMode::default())
    }

    pub fn with_mode(bridge: Bridge, mut app: McpApp, mode: ServerMode) -> Self {
        app.set_native_manifest(Path::new(env!("CARGO_MANIFEST_DIR")).join("../forma/Cargo.toml"));
        Self { bridge, app, mode }
    }

    pub fn serve_io<R: BufRead, W: Write>(&mut self, input: R, mut output: W) -> io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let response = match serde_json::from_str::<Value>(&line) {
                Ok(request) => self.handle_request(request),
                Err(error) => Some(error_response(None, -32700, &error.to_string())),
            };
            if let Some(response) = response {
                serde_json::to_writer(&mut output, &response)?;
                output.write_all(b"\n")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    pub fn invoke_catalog_tool(
        &mut self,
        name: &str,
        arguments: Option<&Value>,
    ) -> Result<Value, ToolError> {
        invoke_catalog_parts(&self.bridge, &mut self.app, name, arguments)
    }

    pub fn read_resource_value(&self, uri: &str) -> Result<Value, String> {
        read_resource_value_from_app(&self.app, uri)
    }

    pub fn invoke_code_mode_search(&self, arguments: Option<&Value>) -> Result<Value, String> {
        code_mode::search_tools(arguments)
    }

    pub fn invoke_code_mode_execute(&mut self, arguments: Option<&Value>) -> Result<Value, String> {
        code_mode::execute_pipeline(arguments, self)
    }

    pub fn handle_request(&mut self, request: Value) -> Option<Value> {
        let Some(obj) = request.as_object() else {
            return Some(error_response(None, -32600, "Invalid Request"));
        };

        let valid_id = match obj.get("id") {
            Some(id) if is_valid_request_id(id) => Some(id.clone()),
            Some(_) => return Some(error_response(None, -32600, "Invalid Request")),
            None => None,
        };

        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(error_response(valid_id, -32600, "Invalid Request"));
        }

        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return Some(error_response(valid_id, -32600, "Invalid Request"));
        };

        let id = valid_id?;
        let params = obj.get("params");

        let response = match method {
            "initialize" => {
                let mut init = json!({
                    "protocolVersion": params
                        .and_then(|params| params.get("protocolVersion"))
                        .and_then(Value::as_str)
                        .unwrap_or("2025-06-18"),
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false },
                    },
                    "serverInfo": {
                        "name": "forma",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                });
                if self.mode == ServerMode::Code {
                    init["instructions"] = json!(
                        "Forma MCP runs in Code Mode by default, exposing `search` and `execute` over 62 Studio IDE and embedded Runtime tools. Call `search` first to discover tools and their schemas, then call `execute` to run multi-step pipelines with `$var` / `${var}` references, data ops, conditionals, and loops in a single round-trip. Pass `--legacy-tools` or set `FORMA_MCP_MODE=tools` to list all 62 tools directly."
                    );
                }
                success_response(id, init)
            }
            "ping" | "shutdown" => success_response(id, json!({})),
            "tools/list" => {
                let tools = match self.mode {
                    ServerMode::Code => protocol::code_mode_tool_definitions(),
                    ServerMode::LegacyTools => protocol::all_tool_definitions(),
                };
                success_response(id, json!({ "tools": tools }))
            }
            "resources/list" => {
                let mut resources = vec![json!({
                    "uri": LANGUAGE_URI,
                    "name": "Forma language",
                    "description": "Implemented language and IDE limitations",
                    "mimeType": "text/markdown",
                })];
                resources.extend(forma::mcp::runtime_resources_json());
                success_response(id, json!({ "resources": resources }))
            }
            "resources/read" => self.resource_response(id, params),
            "tools/call" => self.tool_response(id, params),
            _ => error_response(Some(id), -32601, &format!("Method not found: {method}")),
        };
        Some(response)
    }

    fn resource_response(&self, id: Value, params: Option<&Value>) -> Value {
        let Some(uri) = params
            .and_then(|params| params.get("uri"))
            .and_then(Value::as_str)
        else {
            return error_response(Some(id), -32602, "Unknown resource URI");
        };
        if uri == LANGUAGE_URI {
            return success_response(
                id,
                json!({
                    "contents": [{
                        "uri": LANGUAGE_URI,
                        "text": include_str!("../../../README.md"),
                        "mimeType": "text/markdown",
                    }]
                }),
            );
        }
        match self.app.read_resource(uri) {
            Some(result) => success_response(id, result),
            None => error_response(Some(id), -32602, "Unknown resource URI"),
        }
    }

    fn tool_response(&mut self, id: Value, params: Option<&Value>) -> Value {
        let Some(params) = params.and_then(Value::as_object) else {
            return error_response(Some(id), -32602, "Missing tool parameters");
        };
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return error_response(Some(id), -32602, "Missing tool name");
        };

        let arguments = params.get("arguments");
        let result = match (self.mode, name) {
            (ServerMode::Code, code_mode::SEARCH_TOOL_NAME) => {
                self.invoke_code_mode_search(arguments)
            }
            (ServerMode::Code, code_mode::EXECUTE_TOOL_NAME) => {
                self.invoke_code_mode_execute(arguments)
            }
            _ => match self.invoke_catalog_tool(name, arguments) {
                Ok(value) => Ok(value),
                Err(ToolError::UnknownTool(unknown)) => {
                    return error_response(Some(id), -32602, &format!("Unknown tool: {unknown}"));
                }
                Err(ToolError::Execution(error)) => Err(error),
            },
        };

        let (text, is_error) = match result {
            Ok(result) => (
                serde_json::to_string_pretty(&result).unwrap_or_else(|_| "null".into()),
                false,
            ),
            Err(error) => (error, true),
        };
        success_response(
            id,
            json!({
                "content": [{ "type": "text", "text": text }],
                "isError": is_error,
            }),
        )
    }
}

fn invoke_catalog_parts(
    bridge: &Bridge,
    app: &mut McpApp,
    name: &str,
    arguments: Option<&Value>,
) -> Result<Value, ToolError> {
    if let Some(tool) = protocol::find_tool(name) {
        let validated =
            protocol::validate_arguments(tool, arguments).map_err(ToolError::Execution)?;
        let result = bridge
            .call(name, validated.clone())
            .map_err(|error| ToolError::Execution(error.to_string()))?;
        // The snapshot comes back as a PNG data URL from the page; the server is the only side that
        // can put it on disk, so it writes the file here and hides the payload from the caller.
        if name == "preview_snapshot" {
            return snapshot::finish(result, &validated).map_err(ToolError::Execution);
        }
        Ok(result)
    } else if forma::mcp::is_runtime_tool(name) {
        match arguments {
            None | Some(Value::Null) => app
                .call_tool(name, &json!({}))
                .map_err(ToolError::Execution),
            Some(args @ Value::Object(_)) => {
                app.call_tool(name, args).map_err(ToolError::Execution)
            }
            Some(_) => Err(ToolError::Execution(
                "Tool arguments must be an object".into(),
            )),
        }
    } else {
        Err(ToolError::UnknownTool(name.to_owned()))
    }
}

impl code_mode::PipelineHost for McpServer {
    fn call_tool(&mut self, name: &str, args: Option<&Value>) -> Result<Value, String> {
        self.invoke_catalog_tool(name, args)
            .map_err(ToolError::into_message)
    }

    fn read_resource(&self, uri: &str) -> Result<Value, String> {
        self.read_resource_value(uri)
    }
}

fn read_resource_value_from_app(app: &McpApp, uri: &str) -> Result<Value, String> {
    if uri == LANGUAGE_URI {
        return Ok(Value::String(include_str!("../../../README.md").to_owned()));
    }
    let Some(res) = app.read_resource(uri) else {
        return Err(format!("Unknown resource URI: {uri}"));
    };
    let text = res["contents"][0]["text"]
        .as_str()
        .ok_or_else(|| format!("Invalid resource payload for {uri}"))?;
    if uri == "forma://ui/status" {
        serde_json::from_str(text).map_err(|e| e.to_string())
    } else {
        Ok(Value::String(text.to_owned()))
    }
}

fn is_valid_request_id(value: &Value) -> bool {
    value.is_string() || value.is_i64() || value.is_u64()
}

fn success_response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: Option<Value>, code: i32, message: &str) -> Value {
    match id {
        Some(id) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message },
        }),
        None => json!({
            "jsonrpc": "2.0",
            "error": { "code": code, "message": message },
        }),
    }
}
