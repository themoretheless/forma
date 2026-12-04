//! Built-in Model Context Protocol (MCP) server for Forma applications (`--mcp` / `forma::mcp`).
//!
//! Exposes a zero-dependency stdio JSON-RPC 2.0 MCP server so AI agents can inspect
//! the `.ui` scene, accessibility tree, click buttons (`first`/`second`), switch
//! UI backends (`egui`/`svet`) and target platforms (`desktop`/`ios`/`android`),
//! render pixel snapshots, and launch desktop or Android Emulator windows.

use serde_json::{Value, json};
use std::fmt;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

/// All tool names exposed by [`McpApp`].
pub const RUNTIME_TOOL_NAMES: &[&str] = &[
    "ui_status",
    "ui_controls",
    "ui_accessibility_tree",
    "ui_click",
    "ui_pointer",
    "ui_set_backend",
    "ui_set_platform",
    "ui_source_read",
    "ui_source_write",
    "ui_render_snapshot",
    "ui_events",
    "app_launch",
];

/// Returns `true` when `name` is handled by the embedded Forma runtime MCP server.
pub fn is_runtime_tool(name: &str) -> bool {
    RUNTIME_TOOL_NAMES.contains(&name)
}

/// Runtime state managed by an interactive Forma MCP session.
pub struct McpApp {
    pub runtime: crate::Runtime,
    pub source: String,
    pub template: String,
    pub backend: String,
    pub platform: String,
    pub events: Vec<Value>,
    native_manifest: Option<PathBuf>,
}

impl fmt::Debug for McpApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpApp")
            .field("backend", &self.backend)
            .field("platform", &self.platform)
            .field("control_count", &self.runtime.control_count())
            .field("event_count", &self.events.len())
            .finish()
    }
}

impl Default for McpApp {
    fn default() -> Self {
        Self::new()
    }
}

impl McpApp {
    pub fn new() -> Self {
        let source = crate::TWO_BUTTONS_EXAMPLE.to_string();
        let template = crate::BUTTON_COMPONENT.to_string();
        let runtime =
            crate::Runtime::from_sources(&source, &template).expect("valid built-in TwoButtons.ui");
        Self {
            runtime,
            source,
            template,
            backend: std::env::var("FORMA_BACKEND").unwrap_or_else(|_| "egui".into()),
            platform: std::env::var("FORMA_PLATFORM").unwrap_or_else(|_| "desktop".into()),
            events: Vec::new(),
            native_manifest: None,
        }
    }

    pub fn from_runtime(
        runtime: crate::Runtime,
        source: impl Into<String>,
        template: impl Into<String>,
    ) -> Self {
        Self {
            runtime,
            source: source.into(),
            template: template.into(),
            backend: std::env::var("FORMA_BACKEND").unwrap_or_else(|_| "egui".into()),
            platform: std::env::var("FORMA_PLATFORM").unwrap_or_else(|_| "desktop".into()),
            events: Vec::new(),
            native_manifest: None,
        }
    }

    /// Configures a Cargo manifest used by `app_launch` when hosted in `forma-mcp`.
    pub fn set_native_manifest(&mut self, manifest_path: impl Into<PathBuf>) {
        self.native_manifest = Some(manifest_path.into());
    }

    pub fn controls_json(&self) -> Vec<Value> {
        let count = self.runtime.control_count();
        (0..count)
            .map(|i| {
                let b = self.runtime.control_bounds(i);
                json!({
                    "index": i,
                    "key": self.runtime.control_key(i),
                    "origin": self.runtime.control_origin(i),
                    "label": self.runtime.control_label(i),
                    "action": self.runtime.control_action(i),
                    "clicks": self.runtime.control_clicks(i),
                    "disabled": self.runtime.control_disabled(i),
                    "focused": self.runtime.control_focused(i),
                    "hovered": self.runtime.control_hovered(i),
                    "bounds": b,
                })
            })
            .collect()
    }

    pub fn status_json(&self) -> Value {
        json!({
            "backend": self.backend,
            "platform": self.platform,
            "width": self.runtime.render_width(),
            "height": self.runtime.render_height(),
            "controlCount": self.runtime.control_count(),
            "totalClicks": self.runtime.clicks(),
            "focusedIndex": self.runtime.focused_index(),
            "controls": self.controls_json(),
            "eventCount": self.events.len(),
        })
    }

    pub fn click_control(&mut self, key_or_index: &str) -> Result<Value, String> {
        let count = self.runtime.control_count();
        let idx = if let Ok(parsed) = key_or_index.parse::<usize>() {
            if parsed >= count {
                return Err(format!("Control index {parsed} out of range (0..{count})"));
            }
            parsed
        } else {
            (0..count)
                .find(|&i| {
                    self.runtime.control_key(i) == key_or_index
                        || self.runtime.control_label(i) == key_or_index
                        || (!key_or_index.is_empty()
                            && self.runtime.control_origin(i) == key_or_index)
                })
                .ok_or_else(|| format!("Control '{key_or_index}' not found"))?
        };

        let before = self.runtime.control_clicks(idx);
        self.runtime.focus_control(idx);
        self.runtime.activate_control(idx);
        let _ = self.runtime.sync_ui_bindings_native();
        let after = self.runtime.control_clicks(idx);
        let key = self.runtime.control_key(idx);
        let label = self.runtime.control_label(idx);
        let action = self.runtime.control_action(idx);
        let ev = json!({
            "kind": "clicked",
            "index": idx,
            "key": key,
            "label": label,
            "action": action,
            "clicksBefore": before,
            "clicksAfter": after,
            "backend": self.backend,
            "platform": self.platform,
        });
        self.events.push(ev.clone());
        Ok(ev)
    }

    pub fn pointer_event(&mut self, x: f32, y: f32, kind: &str) -> Result<Value, String> {
        let code = match kind {
            "move" | "0" => 0,
            "down" | "press" | "1" => 1,
            "up" | "release" | "2" => 2,
            "cancel" | "leave" | "3" => 3,
            "click" | "tap" => {
                self.runtime.pointer(x, y, 1);
                self.runtime.pointer(x, y, 2);
                let _ = self.runtime.sync_ui_bindings_native();
                let hit = self.runtime.hit_index(x, y);
                let ev = json!({
                    "kind": "tap",
                    "x": x,
                    "y": y,
                    "hitIndex": hit,
                    "totalClicks": self.runtime.clicks(),
                });
                self.events.push(ev.clone());
                return Ok(ev);
            }
            other => {
                return Err(format!(
                    "Unknown pointer kind '{other}' (expected move|down|up|cancel|click)"
                ));
            }
        };
        self.runtime.pointer(x, y, code);
        let _ = self.runtime.sync_ui_bindings_native();
        Ok(json!({
            "x": x,
            "y": y,
            "kind": kind,
            "hitIndex": self.runtime.hit_index(x, y),
            "totalClicks": self.runtime.clicks(),
        }))
    }

    pub fn load_ui(&mut self, source: &str, template: Option<&str>) -> Result<Value, String> {
        let tpl = template.unwrap_or(&self.template);
        let next = crate::Runtime::from_sources(source, tpl)?;
        self.runtime = next;
        self.source = source.to_string();
        if let Some(t) = template {
            self.template = t.to_string();
        }
        Ok(self.status_json())
    }

    pub fn render_snapshot(
        &self,
        width: Option<u32>,
        height: Option<u32>,
        scale: Option<f32>,
    ) -> Value {
        self.render_snapshot_with_output(width, height, scale, None)
            .unwrap_or_else(|err| json!({ "error": err }))
    }

    pub fn render_snapshot_with_output(
        &self,
        width: Option<u32>,
        height: Option<u32>,
        scale: Option<f32>,
        output_path: Option<&str>,
    ) -> Result<Value, String> {
        let s = scale.unwrap_or(1.0).clamp(0.25, 4.0);
        let w = width.unwrap_or_else(|| (self.runtime.render_width() * s).round().max(1.0) as u32);
        let h =
            height.unwrap_or_else(|| (self.runtime.render_height() * s).round().max(1.0) as u32);
        let pixels = self.runtime.pixels(w, h, s);
        let non_empty = pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
        // FNV-1a checksum of RGBA buffer for deterministic snapshot assertions
        let mut hash: u64 = 0xcbf29ce484222325;
        for &b in &pixels {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        let mut out = json!({
            "width": w,
            "height": h,
            "scale": s,
            "byteLength": pixels.len(),
            "opaqueOrTranslucentPixels": non_empty,
            "fnv1a64": format!("{hash:016x}"),
            "backend": self.backend,
            "platform": self.platform,
        });
        if let Some(raw_path) = output_path {
            let png = encode_rgba_png(w, h, &pixels)?;
            let saved = write_snapshot_png(raw_path, &png)?;
            if let Some(obj) = out.as_object_mut() {
                obj.insert("pngPath".into(), json!(saved));
                obj.insert("pngByteLength".into(), json!(png.len()));
            }
        }
        Ok(out)
    }

    /// Reads a Forma Runtime MCP resource (`forma://ui/source` or `forma://ui/status`).
    pub fn read_resource(&self, uri: &str) -> Option<Value> {
        match uri {
            "forma://ui/source" => Some(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "text/plain",
                    "text": self.source
                }]
            })),
            "forma://ui/status" => Some(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": serde_json::to_string_pretty(&self.status_json()).unwrap_or_default()
                }]
            })),
            _ => None,
        }
    }

    pub fn handle_request(&mut self, req: &Value) -> Option<Value> {
        let Some(obj) = req.as_object() else {
            return Some(jsonrpc_error(None, -32600, "Invalid Request"));
        };
        let valid_id = match obj.get("id") {
            Some(id) if is_valid_request_id(id) => Some(id.clone()),
            Some(_) => return Some(jsonrpc_error(None, -32600, "Invalid Request")),
            None => None,
        };
        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(jsonrpc_error(valid_id, -32600, "Invalid Request"));
        }
        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return Some(jsonrpc_error(valid_id, -32600, "Invalid Request"));
        };
        // JSON-RPC notifications have no "id" and expect no response.
        let id = valid_id?;
        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        let response: Result<Value, (i32, String)> = match method {
            "initialize" => Ok(json!({
                "protocolVersion": params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("2025-06-18"),
                "capabilities": {
                    "tools": {},
                    "resources": {}
                },
                "serverInfo": {
                    "name": "forma-app-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            })),
            "ping" | "shutdown" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": runtime_tool_definitions()
            })),
            "resources/list" => Ok(json!({
                "resources": runtime_resources_json()
            })),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                self.read_resource(uri)
                    .ok_or_else(|| (-32602, format!("Unknown resource URI: {uri}")))
            }
            "tools/call" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(jsonrpc_error(Some(id), -32602, "Missing tool name"));
                };
                if !is_runtime_tool(name) {
                    return Some(jsonrpc_error(
                        Some(id),
                        -32602,
                        &format!("Unknown tool: {name}"),
                    ));
                }
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.call_tool(name, &args) {
                    Ok(val) => Ok(json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string())
                        }],
                        "isError": false
                    })),
                    Err(err) => Ok(json!({
                        "isError": true,
                        "content": [{
                            "type": "text",
                            "text": err
                        }]
                    })),
                }
            }
            _ => Err((-32601, format!("Method not found: {method}"))),
        };

        Some(match response {
            Ok(result) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            }),
            Err((code, message)) => jsonrpc_error(Some(id), code, &message),
        })
    }

    pub fn call_tool(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "ui_status" => Ok(self.status_json()),
            "ui_controls" => Ok(json!({ "controls": self.controls_json() })),
            "ui_accessibility_tree" => {
                let raw = self.runtime.accessibility_tree_json();
                serde_json::from_str(&raw).map_err(|e| e.to_string())
            }
            "ui_click" => {
                let target = args
                    .get("key")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .or_else(|| {
                        args.get("index")
                            .and_then(Value::as_u64)
                            .map(|n| n.to_string())
                    })
                    .ok_or("Provide 'key' (e.g. 'first' or 'second') or 'index' (0, 1)")?;
                self.click_control(&target)
            }
            "ui_pointer" => {
                let x = args
                    .get("x")
                    .and_then(Value::as_f64)
                    .ok_or("Missing numeric 'x'")? as f32;
                let y = args
                    .get("y")
                    .and_then(Value::as_f64)
                    .ok_or("Missing numeric 'y'")? as f32;
                let kind = args.get("kind").and_then(Value::as_str).unwrap_or("click");
                self.pointer_event(x, y, kind)
            }
            "ui_set_backend" => {
                let b = args.get("backend").and_then(Value::as_str).unwrap_or("");
                if !matches!(b, "egui" | "svet" | "ask") {
                    return Err("backend must be 'egui', 'svet', or 'ask'".into());
                }
                self.backend = b.to_string();
                self.events
                    .push(json!({"kind": "backend_changed", "backend": b}));
                Ok(self.status_json())
            }
            "ui_set_platform" => {
                let p = args.get("platform").and_then(Value::as_str).unwrap_or("");
                if !matches!(p, "desktop" | "ios" | "android") {
                    return Err("platform must be 'desktop', 'ios', or 'android'".into());
                }
                self.platform = p.to_string();
                self.events
                    .push(json!({"kind": "platform_changed", "platform": p}));
                Ok(self.status_json())
            }
            "ui_source_read" => Ok(json!({
                "source": self.source,
                "template": self.template
            })),
            "ui_source_write" => {
                let source = args
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or("Missing 'source' .ui markup")?;
                let template = args.get("template").and_then(Value::as_str);
                self.load_ui(source, template)
            }
            "ui_render_snapshot" => {
                let w = args.get("width").and_then(Value::as_u64).map(|v| v as u32);
                let h = args.get("height").and_then(Value::as_u64).map(|v| v as u32);
                let s = args.get("scale").and_then(Value::as_f64).map(|v| v as f32);
                let out_path = args.get("outputPath").and_then(Value::as_str);
                self.render_snapshot_with_output(w, h, s, out_path)
            }
            "ui_events" => {
                let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
                let out = self.events.clone();
                if clear {
                    self.events.clear();
                }
                Ok(json!({ "events": out }))
            }
            "app_launch" => {
                let backend = args
                    .get("backend")
                    .and_then(Value::as_str)
                    .unwrap_or(&self.backend)
                    .to_string();
                let platform = args
                    .get("platform")
                    .and_then(Value::as_str)
                    .unwrap_or(&self.platform)
                    .to_string();
                self.backend = backend.clone();
                self.platform = platform.clone();
                launch_target(&backend, &platform, self.native_manifest.as_deref())
            }
            _ => Err(format!("Unknown tool: {name}")),
        }
    }
}

fn is_valid_request_id(value: &Value) -> bool {
    value.is_string() || value.is_i64() || value.is_u64()
}

fn jsonrpc_error(id: Option<Value>, code: i32, message: &str) -> Value {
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

fn launch_target(
    backend: &str,
    platform: &str,
    native_manifest: Option<&Path>,
) -> Result<Value, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::process::{Command, Stdio};
        if platform == "android" {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(Path::parent)
                .unwrap_or_else(|| Path::new("."));
            let script = root.join("scripts/run-android-emulator.sh");
            if script.exists() {
                let flag = match backend {
                    "egui" => "--egui",
                    "svet" => "--svet",
                    _ => "--ask",
                };
                let child = Command::new(&script)
                    .arg(flag)
                    .current_dir(root)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("Failed to spawn Android emulator script: {e}"))?;
                return Ok(json!({
                    "launched": "android-emulator",
                    "pid": child.id(),
                    "backend": backend,
                    "platform": platform,
                }));
            }
        }
        let mut cmd = if let Some(manifest) = native_manifest {
            let mut cmd = Command::new("cargo");
            cmd.arg("run")
                .arg("--quiet")
                .arg("--manifest-path")
                .arg(manifest)
                .arg("--features")
                .arg("native")
                .arg("--");
            cmd
        } else {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            Command::new(exe)
        };
        cmd.arg("--platform").arg(platform);
        if matches!(backend, "egui" | "svet") {
            cmd.arg("--backend").arg(backend);
        } else {
            cmd.arg("--ask");
        }
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to launch native window: {e}"))?;
        Ok(json!({
            "launched": "native-window",
            "pid": child.id(),
            "backend": backend,
            "platform": platform,
        }))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (backend, platform, native_manifest);
        Err("app_launch is only available on native targets".into())
    }
}

/// Returns the MCP resource descriptors for the embedded Forma Runtime.
pub fn runtime_resources_json() -> Vec<Value> {
    vec![
        json!({
            "uri": "forma://ui/source",
            "name": "Active .ui markup",
            "description": "Current .ui markup loaded in the Forma Runtime",
            "mimeType": "text/plain"
        }),
        json!({
            "uri": "forma://ui/status",
            "name": "Runtime status & controls",
            "description": "JSON snapshot of backend, platform, and interactive controls",
            "mimeType": "application/json"
        }),
    ]
}

fn annotations(read_only: bool) -> Value {
    json!({
        "readOnlyHint": read_only,
        "destructiveHint": false,
        "openWorldHint": false,
    })
}

/// Returns the MCP tool descriptors for the embedded Forma Runtime.
pub fn runtime_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "ui_status",
            "description": "Read current Forma UI runtime status: active backend (egui/svet), platform (desktop/ios/android), viewport dimensions, controls, and click counts",
            "inputSchema": {
                "type": "object",
                "properties": {}
            },
            "annotations": annotations(true)
        }),
        json!({
            "name": "ui_controls",
            "description": "List all controls in the active .ui scene with their keys, labels, actions, bounds, and click counts",
            "inputSchema": {
                "type": "object",
                "properties": {}
            },
            "annotations": annotations(true)
        }),
        json!({
            "name": "ui_accessibility_tree",
            "description": "Read the semantic AccessKit-compatible accessibility tree of the active .ui scene",
            "inputSchema": {
                "type": "object",
                "properties": {}
            },
            "annotations": annotations(true)
        }),
        json!({
            "name": "ui_click",
            "description": "Activate/click a button in the .ui scene by its key (e.g. 'first' or 'second'), label, or zero-based index",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": { "type": "string", "description": "Control key (e.g. 'first', 'second') or label" },
                    "index": { "type": "integer", "description": "Zero-based control index" }
                }
            },
            "annotations": annotations(false)
        }),
        json!({
            "name": "ui_pointer",
            "description": "Send a pointer or touch event (move, down, up, cancel, click) at logical coordinates (x, y)",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "kind": { "type": "string", "enum": ["move", "down", "up", "cancel", "click"] }
                },
                "required": ["x", "y"]
            },
            "annotations": annotations(false)
        }),
        json!({
            "name": "ui_set_backend",
            "description": "Switch the UI execution backend between 'egui' (Immediate-Mode), 'svet' (Reactive GPU/UMA), or 'ask'",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "backend": { "type": "string", "enum": ["egui", "svet", "ask"] }
                },
                "required": ["backend"]
            },
            "annotations": annotations(false)
        }),
        json!({
            "name": "ui_set_platform",
            "description": "Switch the target platform between 'desktop', 'ios', and 'android'",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "platform": { "type": "string", "enum": ["desktop", "ios", "android"] }
                },
                "required": ["platform"]
            },
            "annotations": annotations(false)
        }),
        json!({
            "name": "ui_source_read",
            "description": "Read the active .ui markup and component template",
            "inputSchema": {
                "type": "object",
                "properties": {}
            },
            "annotations": annotations(true)
        }),
        json!({
            "name": "ui_source_write",
            "description": "Hot-reload new .ui markup into the Forma Runtime",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": ".ui markup source" },
                    "template": { "type": "string", "description": "Optional component template .ui source" }
                },
                "required": ["source"]
            },
            "annotations": annotations(false)
        }),
        json!({
            "name": "ui_render_snapshot",
            "description": "Render the current .ui scene to an RGBA pixel buffer (and optionally write a .png file) and return dimensions, coverage, and deterministic FNV-1a checksum",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "scale": { "type": "number" },
                    "outputPath": {
                        "type": "string",
                        "description": "Optional .png destination under .forma/ or the OS temp/scratch directory for multimodal visual inspection"
                    }
                }
            },
            "annotations": annotations(true)
        }),
        json!({
            "name": "ui_events",
            "description": "Read recorded UI interaction events (button clicks, backend/platform switches)",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "clear": { "type": "boolean" }
                }
            },
            "annotations": annotations(false)
        }),
        json!({
            "name": "app_launch",
            "description": "Spawn a native window (desktop/ios) or launch the APK in the Android Emulator with the chosen backend (egui/svet)",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "backend": { "type": "string", "enum": ["egui", "svet", "ask"] },
                    "platform": { "type": "string", "enum": ["desktop", "ios", "android"] }
                }
            },
            "annotations": annotations(false)
        }),
    ]
}

/// Runs the stdio JSON-RPC 2.0 MCP server loop until EOF.
pub fn serve_stdio(mut app: McpApp) -> Result<(), String> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = jsonrpc_error(None, -32700, &format!("Parse error: {e}"));
                writeln!(stdout, "{err}").map_err(|e| e.to_string())?;
                stdout.flush().ok();
                continue;
            }
        };
        if let Some(resp) = app.handle_request(&req) {
            writeln!(stdout, "{resp}").map_err(|e| e.to_string())?;
            stdout.flush().ok();
        }
    }
    Ok(())
}

fn png_crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in chunk_type.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    out.extend_from_slice(&png_crc32(chunk_type, data).to_be_bytes());
}

pub(crate) fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "PNG dimensions overflow".to_string())?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err(format!(
            "Invalid RGBA buffer length {} for {}x{} image",
            rgba.len(),
            width,
            height
        ));
    }
    let row_bytes = (width as usize) * 4;
    let mut filtered = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for row in rgba.chunks_exact(row_bytes) {
        filtered.push(0); // Filter type 0 (None)
        filtered.extend_from_slice(row);
    }

    let mut zlib = Vec::with_capacity(filtered.len() + (filtered.len() / 65_535 + 1) * 5 + 6);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = if filtered.is_empty() {
        vec![&[]]
    } else {
        filtered.chunks(65_535).collect()
    };
    for (idx, block) in chunks.iter().enumerate() {
        let is_last = idx + 1 == chunks.len();
        zlib.push(u8::from(is_last));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in &filtered {
        s1 = (s1 + u32::from(b)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    zlib.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // 8-bit
    ihdr[9] = 6; // RGBA
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

fn write_snapshot_png(raw_path: &str, png: &[u8]) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (raw_path, png);
        Err("Writing PNG files is not supported on wasm32".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::fs;
        use std::path::Component;

        let trimmed = raw_path.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err("outputPath must be a non-empty .png path".into());
        }
        if !trimmed.to_ascii_lowercase().ends_with(".png") {
            return Err("outputPath must end with .png".into());
        }
        let candidate = Path::new(trimmed);
        if candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return Err("outputPath must not contain '..' segments".into());
        }

        use cap_fs_ext::DirExt;
        use cap_std::{
            ambient_authority,
            fs::{Dir, OpenOptions},
        };
        use std::io::{ErrorKind, Write};
        use std::sync::atomic::{AtomicU64, Ordering};

        fn descend(dir: &Dir, name: &std::ffi::OsStr) -> std::io::Result<Dir> {
            match dir.create_dir(name) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            dir.open_dir_nofollow(name)
        }

        let temp = std::env::temp_dir();
        let (base, relative) = if let Ok(rest) = candidate.strip_prefix(".forma") {
            (
                std::env::current_dir().map_err(|e| e.to_string())?,
                Path::new(".forma").join(rest),
            )
        } else {
            let mut roots = vec![temp.clone()];
            if let Ok(canonical) = fs::canonicalize(temp) {
                roots.push(canonical);
            }
            roots
                .into_iter()
                .find_map(|root| {
                    let relative = candidate.strip_prefix(&root).ok()?.to_owned();
                    Some((root, relative))
                })
                .or_else(|| {
                    let home = std::env::home_dir()?;
                    let relative = candidate.strip_prefix(&home).ok()?;
                    relative
                        .starts_with(".gemini/antigravity/brain")
                        .then(|| (home, relative.to_owned()))
                })
                .ok_or("outputPath must be under .forma, temp or agent scratch")?
        };
        let file = relative.file_name().ok_or("Missing PNG filename")?;
        let mut dir =
            Dir::open_ambient_dir(&base, ambient_authority()).map_err(|e| e.to_string())?;
        for part in relative.parent().unwrap_or(Path::new("")).components() {
            if let Component::Normal(name) = part {
                dir = descend(&dir, name).map_err(|e| e.to_string())?;
            }
        }
        if dir.symlink_metadata(file).is_ok_and(|m| m.is_symlink()) {
            return Err("Refusing to overwrite symlink at outputPath".into());
        }
        // Replace the directory entry atomically, including when the old file has other hard links.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let (tmp, mut out) = loop {
            let name = format!(
                ".snapshot-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            match dir.open_with(&name, OpenOptions::new().write(true).create_new(true)) {
                Ok(out) => break (name, out),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        };
        let result = out.write_all(png);
        drop(out);
        if let Err(e) = result.and_then(|()| dir.rename(&tmp, &dir, file)) {
            let _ = dir.remove_file(tmp);
            return Err(e.to_string());
        }
        Ok(base.join(relative).to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests;
