use crate::protocol::{self, CatalogEntry};
use serde_json::{Map, Value, json};

pub const OPENCLI_VERSION: &str = "0.1";

pub fn to_kebab_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    let mut prev_sep = true;
    let mut prev_lower_or_digit = false;

    for ch in name.chars() {
        if ch == '_' || ch == '-' {
            if !prev_sep {
                out.push('-');
                prev_sep = true;
            }
            prev_lower_or_digit = false;
        } else if ch.is_ascii_uppercase() {
            if !prev_sep && prev_lower_or_digit {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
            prev_lower_or_digit = false;
        } else {
            out.push(ch);
            prev_sep = false;
            prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }

    while out.ends_with('-') {
        out.pop();
    }
    out
}

pub fn opencli_document() -> Value {
    let mut commands = built_in_commands();
    for entry in protocol::all_catalog_entries() {
        commands.push(catalog_command(entry));
    }

    json!({
        "opencli": OPENCLI_VERSION,
        "info": {
            "title": "Forma CLI",
            "summary": "Unified OpenCLI and MCP command-line interface for Forma Studio and embedded Forma Runtime",
            "description": "Exposes all 58 Forma Studio bridge and embedded Runtime operations, Code Mode search/execute pipelines, OpenCLI specification export, and stdio MCP server startup.",
            "version": env!("CARGO_PKG_VERSION"),
            "license": {
                "name": "MIT OR Apache-2.0",
                "identifier": "MIT OR Apache-2.0"
            }
        },
        "conventions": {
            "groupOptions": false,
            "optionArgumentSeparator": " "
        },
        "options": global_options(),
        "commands": commands,
        "exitCodes": [
            { "code": 0, "description": "Success" },
            { "code": 1, "description": "Execution or Studio bridge error" },
            { "code": 2, "description": "Invalid CLI arguments or unknown command" }
        ],
        "examples": [
            "forma-cli ui_status",
            "forma-cli ui-click --key first",
            "forma-cli file-read --path ui/Demo.ui",
            "forma-cli search --query state --domain design",
            "forma-cli execute --json '{\"steps\":[{\"tool\":\"ui_status\"}]}'",
            "forma-cli opencli --check protocol/opencli.json"
        ]
    })
}

pub fn opencli_document_pretty() -> String {
    let mut text = serde_json::to_string_pretty(&opencli_document())
        .expect("OpenCLI document serialization must succeed");
    text.push('\n');
    text
}

fn global_options() -> Vec<Value> {
    vec![
        option_value(
            "--bridge",
            Vec::new(),
            "Path to the Forma Studio .forma/bridge.json descriptor (defaults to FORMA_MCP_BRIDGE or workspace lookup)",
            false,
            true,
            Some(vec![json!({
                "name": "path",
                "arity": { "minimum": 1, "maximum": 1 },
                "description": "Filesystem path to bridge.json"
            })]),
        ),
        option_value(
            "--source",
            Vec::new(),
            "Path to a .ui scene file to load into the embedded Runtime",
            false,
            true,
            Some(vec![json!({
                "name": "path",
                "arity": { "minimum": 1, "maximum": 1 },
                "description": "Filesystem path to .ui scene file"
            })]),
        ),
        option_value(
            "--template",
            Vec::new(),
            "Path to a component template .ui file for the embedded Runtime",
            false,
            true,
            Some(vec![json!({
                "name": "path",
                "arity": { "minimum": 1, "maximum": 1 },
                "description": "Filesystem path to component template .ui file"
            })]),
        ),
        option_value(
            "--backend",
            vec!["-b".into()],
            "Initial embedded Runtime backend",
            false,
            true,
            Some(vec![json!({
                "name": "backend",
                "arity": { "minimum": 1, "maximum": 1 },
                "acceptedValues": ["egui", "svet", "ask"],
                "description": "UI backend identifier"
            })]),
        ),
        option_value(
            "--platform",
            vec!["-p".into()],
            "Initial embedded Runtime target platform",
            false,
            true,
            Some(vec![json!({
                "name": "platform",
                "arity": { "minimum": 1, "maximum": 1 },
                "acceptedValues": ["desktop", "ios", "android"],
                "description": "Target platform identifier"
            })]),
        ),
        option_value(
            "--compact",
            Vec::new(),
            "Emit single-line compact JSON output instead of pretty-printed JSON",
            false,
            true,
            Some(vec![json!({
                "name": "enabled",
                "arity": { "minimum": 0, "maximum": 1 },
                "acceptedValues": ["true", "false"],
                "description": "Optional boolean flag"
            })]),
        ),
    ]
}

fn built_in_commands() -> Vec<Value> {
    vec![
        json!({
            "name": "opencli",
            "description": "Print, write, or verify the OpenCLI 0.1 specification document for forma-cli",
            "options": [
                option_value(
                    "--output",
                    vec!["-o".into()],
                    "Write the generated OpenCLI document to a file path",
                    false,
                    false,
                    Some(vec![json!({
                        "name": "path",
                        "arity": { "minimum": 1, "maximum": 1 },
                        "description": "Destination JSON file path"
                    })]),
                ),
                option_value(
                    "--check",
                    Vec::new(),
                    "Verify an existing OpenCLI file matches the generated document (exits non-zero on drift)",
                    false,
                    false,
                    Some(vec![json!({
                        "name": "path",
                        "arity": { "minimum": 1, "maximum": 1 },
                        "description": "OpenCLI JSON file path to verify"
                    })]),
                ),
            ],
            "metadata": [{ "name": "builtin", "value": true }]
        }),
        json!({
            "name": "list",
            "description": "List available Forma Studio and embedded Runtime commands",
            "options": [
                option_value(
                    "--domain",
                    Vec::new(),
                    "Filter by tool domain",
                    false,
                    false,
                    Some(vec![json!({
                        "name": "domain",
                        "arity": { "minimum": 1, "maximum": 1 },
                        "acceptedValues": ["project", "design", "runtime", "ui"],
                        "description": "Domain name"
                    })]),
                ),
                option_value(
                    "--target",
                    Vec::new(),
                    "Filter by execution target",
                    false,
                    false,
                    Some(vec![json!({
                        "name": "target",
                        "arity": { "minimum": 1, "maximum": 1 },
                        "acceptedValues": ["studio", "embedded"],
                        "description": "Target name"
                    })]),
                ),
                option_value(
                    "--read-only",
                    vec!["--readOnly".into()],
                    "Filter by read-only tools",
                    false,
                    false,
                    Some(vec![json!({
                        "name": "readOnly",
                        "arity": { "minimum": 0, "maximum": 1 },
                        "acceptedValues": ["true", "false"],
                        "description": "Optional boolean value"
                    })]),
                ),
            ],
            "metadata": [{ "name": "builtin", "value": true }]
        }),
        json!({
            "name": "search",
            "description": "Search Forma tools and schemas using the Code Mode catalog index",
            "options": [
                option_value(
                    "--query",
                    Vec::new(),
                    "Case-insensitive search keywords across tool name, description, domain, target, and parameters",
                    false,
                    false,
                    Some(vec![json!({ "name": "query", "arity": { "minimum": 1, "maximum": 1 }, "description": "string" })]),
                ),
                option_value(
                    "--name",
                    Vec::new(),
                    "Filter by exact tool name",
                    false,
                    false,
                    Some(vec![json!({ "name": "name", "arity": { "minimum": 1, "maximum": 1 }, "description": "string" })]),
                ),
                option_value(
                    "--names",
                    Vec::new(),
                    "Comma-separated list of exact tool names (may be repeated)",
                    false,
                    false,
                    Some(vec![json!({ "name": "names", "arity": { "minimum": 1, "maximum": 1 }, "description": "string[]" })]),
                ),
                option_value(
                    "--domain",
                    Vec::new(),
                    "Filter by domain",
                    false,
                    false,
                    Some(vec![json!({ "name": "domain", "arity": { "minimum": 1, "maximum": 1 }, "acceptedValues": ["project", "design", "runtime", "ui"], "description": "enum" })]),
                ),
                option_value(
                    "--target",
                    Vec::new(),
                    "Filter by execution target",
                    false,
                    false,
                    Some(vec![json!({ "name": "target", "arity": { "minimum": 1, "maximum": 1 }, "acceptedValues": ["studio", "embedded"], "description": "enum" })]),
                ),
                option_value(
                    "--read-only",
                    vec!["--readOnly".into()],
                    "Filter by read-only hint",
                    false,
                    false,
                    Some(vec![json!({ "name": "readOnly", "arity": { "minimum": 0, "maximum": 1 }, "acceptedValues": ["true", "false"], "description": "boolean" })]),
                ),
                option_value(
                    "--no-schema",
                    Vec::new(),
                    "Omit full inputSchema from matched results",
                    false,
                    false,
                    None,
                ),
                option_value(
                    "--limit",
                    Vec::new(),
                    "Maximum number of matches to return",
                    false,
                    false,
                    Some(vec![json!({ "name": "limit", "arity": { "minimum": 1, "maximum": 1 }, "description": "integer >= 1" })]),
                ),
                json_input_option(),
            ],
            "metadata": [{ "name": "builtin", "value": true }, { "name": "codeMode", "value": true }]
        }),
        json!({
            "name": "execute",
            "description": "Execute a structured Code Mode pipeline JSON payload from --json or stdin",
            "options": [json_input_option()],
            "metadata": [{ "name": "builtin", "value": true }, { "name": "codeMode", "value": true }]
        }),
        json!({
            "name": "mcp",
            "description": "Start the Forma MCP stdio JSON-RPC 2.0 server (Code Mode by default)",
            "options": [
                option_value(
                    "--code-mode",
                    Vec::new(),
                    "Expose Code Mode meta-tools (search and execute) on tools/list (default)",
                    false,
                    false,
                    None,
                ),
                option_value(
                    "--legacy-tools",
                    vec!["--all-tools".into()],
                    "Expose all 58 individual Studio and Runtime tools directly on tools/list",
                    false,
                    false,
                    None,
                ),
            ],
            "metadata": [{ "name": "builtin", "value": true }]
        }),
    ]
}

fn json_input_option() -> Value {
    option_value(
        "--json",
        Vec::new(),
        "Pass arguments as a JSON object, @file path, or '-' for stdin",
        false,
        false,
        Some(vec![json!({
            "name": "payload",
            "arity": { "minimum": 1, "maximum": 1 },
            "description": "JSON object string, @path/to/file.json, or '-'"
        })]),
    )
}

fn catalog_command(entry: &CatalogEntry) -> Value {
    let kebab = to_kebab_case(&entry.name);
    let aliases = if kebab != entry.name {
        vec![kebab]
    } else {
        Vec::new()
    };
    let required = protocol::required_arguments(entry);
    let mut options = Vec::new();
    if let Some(props) = entry
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
    {
        for (prop_name, schema) in props {
            options.push(property_option(
                prop_name,
                schema,
                required.iter().any(|r| r == prop_name),
            ));
        }
    }
    options.push(json_input_option());

    let mut cmd = Map::new();
    cmd.insert("name".into(), json!(entry.name));
    if !aliases.is_empty() {
        cmd.insert("aliases".into(), json!(aliases));
    }
    cmd.insert("description".into(), json!(entry.description));
    cmd.insert("options".into(), Value::Array(options));
    cmd.insert(
        "metadata".into(),
        json!([
            { "name": "domain", "value": entry.domain },
            { "name": "target", "value": entry.target },
            { "name": "readOnly", "value": entry.read_only },
            { "name": "destructive", "value": entry.destructive }
        ]),
    );
    Value::Object(cmd)
}

fn property_option(prop_name: &str, schema: &Value, is_required: bool) -> Value {
    let flag_kebab = to_kebab_case(prop_name);
    let long_name = format!("--{flag_kebab}");
    let aliases = if flag_kebab != prop_name {
        vec![format!("--{prop_name}")]
    } else {
        Vec::new()
    };

    let is_boolean = schema.get("type").and_then(Value::as_str) == Some("boolean");
    let description = schema
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{prop_name} ({})", schema_type_summary(schema)));

    let arity = if is_boolean {
        json!({ "minimum": 0, "maximum": 1 })
    } else {
        json!({ "minimum": 1, "maximum": 1 })
    };

    let mut arg = Map::new();
    arg.insert("name".into(), json!(prop_name));
    arg.insert("arity".into(), arity);
    if let Some(accepted) = schema.get("enum").and_then(Value::as_array) {
        arg.insert("acceptedValues".into(), Value::Array(accepted.clone()));
    } else if is_boolean {
        arg.insert("acceptedValues".into(), json!(["true", "false"]));
    }
    arg.insert("description".into(), json!(schema_type_summary(schema)));

    option_value(
        &long_name,
        aliases,
        &description,
        is_required,
        false,
        Some(vec![Value::Object(arg)]),
    )
}

fn schema_type_summary(schema: &Value) -> String {
    if let Some(variants) = schema.get("anyOf").and_then(Value::as_array) {
        let parts: Vec<String> = variants.iter().map(schema_type_summary).collect();
        return parts.join(" | ");
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("string") => {
            if schema.get("enum").is_some() {
                "enum".into()
            } else if schema.get("minLength").is_some() {
                "path".into()
            } else {
                "string".into()
            }
        }
        Some("integer") => {
            if schema.get("minimum").and_then(Value::as_i64) == Some(1) {
                "positiveInt".into()
            } else if schema.get("minimum").and_then(Value::as_i64) == Some(0) {
                "nonnegativeInt".into()
            } else {
                "integer".into()
            }
        }
        Some(other) => other.into(),
        None => "any".into(),
    }
}

fn option_value(
    name: &str,
    aliases: Vec<String>,
    description: &str,
    required: bool,
    recursive: bool,
    arguments: Option<Vec<Value>>,
) -> Value {
    let mut obj = Map::new();
    obj.insert("name".into(), json!(name));
    if !aliases.is_empty() {
        obj.insert("aliases".into(), json!(aliases));
    }
    obj.insert("description".into(), json!(description));
    if required {
        obj.insert("required".into(), json!(true));
    }
    if recursive {
        obj.insert("recursive".into(), json!(true));
    }
    if let Some(args) = arguments {
        obj.insert("arguments".into(), Value::Array(args));
    }
    Value::Object(obj)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn kebab_case_converts_snake_and_camel_names() {
        assert_eq!(to_kebab_case("file_read"), "file-read");
        assert_eq!(to_kebab_case("expectedContent"), "expected-content");
        assert_eq!(to_kebab_case("stableId"), "stable-id");
        assert_eq!(to_kebab_case("readOnly"), "read-only");
        assert_eq!(to_kebab_case("search"), "search");
    }

    #[test]
    fn opencli_document_contains_schema_and_all_63_unique_commands() {
        let doc = opencli_document();
        assert_eq!(doc["opencli"], "0.1");
        assert!(doc["info"]["title"].is_string());
        assert!(doc["conventions"].is_object());
        assert!(doc["options"].is_array());
        assert!(doc["exitCodes"].is_array());
        assert!(doc["examples"].is_array());

        let commands = doc["commands"].as_array().unwrap();
        assert_eq!(commands.len(), 63);

        let mut seen = BTreeSet::new();
        for cmd in commands {
            let name = cmd["name"].as_str().unwrap().to_owned();
            assert!(seen.insert(name.clone()), "duplicate command name {name}");
            if let Some(aliases) = cmd.get("aliases").and_then(Value::as_array) {
                for alias in aliases {
                    let alias_str = alias.as_str().unwrap().to_owned();
                    assert!(
                        seen.insert(alias_str.clone()),
                        "duplicate command alias {alias_str}"
                    );
                }
            }
        }
    }

    #[test]
    fn checked_in_opencli_json_matches_generated_document() {
        let checked_in = include_str!("../../../protocol/opencli.json").replace("\r\n", "\n");
        let generated = opencli_document_pretty();
        assert_eq!(
            checked_in, generated,
            "protocol/opencli.json drifted; regenerate via `forma-cli opencli --output protocol/opencli.json`"
        );
    }
}
