use crate::bridge::Bridge;
use crate::protocol::{self, CatalogEntry};
use crate::{McpServer, ServerMode, ToolError, code_mode, opencli};
use forma::mcp::McpApp;
use serde_json::{Map, Value, json};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

pub const EXIT_OK: i32 = 0;
pub const EXIT_EXEC_ERROR: i32 = 1;
pub const EXIT_USAGE_ERROR: i32 = 2;

#[derive(Debug, Default)]
struct GlobalOptions {
    bridge: Option<PathBuf>,
    source: Option<PathBuf>,
    template: Option<PathBuf>,
    backend: Option<&'static str>,
    platform: Option<&'static str>,
    compact: bool,
}

pub fn parse_backend_value(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "egui" | "1" => Some("egui"),
        "svet" | "2" => Some("svet"),
        "ask" | "choose" => Some("ask"),
        _ => None,
    }
}

pub fn parse_platform_value(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "desktop" | "macos" | "windows" | "linux" => Some("desktop"),
        "ios" | "iphone" | "ipad" => Some("ios"),
        "android" | "pixel" => Some("android"),
        _ => None,
    }
}

pub fn build_app(
    source_path: Option<&PathBuf>,
    template_path: Option<&PathBuf>,
    backend: Option<&str>,
    platform: Option<&str>,
) -> Result<McpApp, String> {
    let mut app = if let Some(src_path) = source_path {
        let source = std::fs::read_to_string(src_path)
            .map_err(|e| format!("Cannot read source {}: {e}", src_path.display()))?;
        let template = match template_path {
            Some(tpl_path) => std::fs::read_to_string(tpl_path)
                .map_err(|e| format!("Cannot read template {}: {e}", tpl_path.display()))?,
            None => forma::BUTTON_COMPONENT.to_owned(),
        };
        let runtime = forma::Runtime::from_sources(&source, &template)?;
        McpApp::from_runtime(runtime, source, template)
    } else {
        McpApp::new()
    };

    if let Some(b) = backend {
        app.backend = b.to_owned();
    }
    if let Some(p) = platform {
        app.platform = p.to_owned();
    }
    app.runtime
        .set_svet_document_scheduling(app.backend == "svet");
    Ok(app)
}

pub fn build_bridge(override_path: Option<&PathBuf>) -> Result<Bridge, String> {
    match override_path {
        Some(path) => Ok(Bridge::new(path.clone())),
        None => Bridge::from_environment().map_err(|e| e.to_string()),
    }
}

pub fn main_entry() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stdin = io::stdin();
    let stdout = io::stdout();
    let stderr = io::stderr();
    let code = run_cli(&args, stdin.lock(), stdout.lock(), stderr.lock());
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

pub fn run_cli<R: BufRead, W: Write, E: Write>(
    args: &[String],
    mut stdin: R,
    mut stdout: W,
    mut stderr: E,
) -> i32 {
    let mut globals = GlobalOptions::default();
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = &args[idx];
        match arg.as_str() {
            "--help" | "-h" => {
                let _ = write!(stdout, "{}", root_help_text());
                return EXIT_OK;
            }
            "--version" | "-V" => {
                let _ = writeln!(stdout, "forma-cli {}", env!("CARGO_PKG_VERSION"));
                return EXIT_OK;
            }
            "--opencli" => {
                return cmd_opencli(&args[idx + 1..], &mut stdout, &mut stderr);
            }
            "--compact" => {
                globals.compact = true;
                idx += 1;
            }
            "--egui" => {
                globals.backend = Some("egui");
                idx += 1;
            }
            "--svet" => {
                globals.backend = Some("svet");
                idx += 1;
            }
            "--ask" | "--choose-backend" => {
                globals.backend = Some("ask");
                idx += 1;
            }
            "--desktop" => {
                globals.platform = Some("desktop");
                idx += 1;
            }
            "--ios" => {
                globals.platform = Some("ios");
                idx += 1;
            }
            "--android" => {
                globals.platform = Some("android");
                idx += 1;
            }
            "--bridge" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        "Missing value for --bridge",
                    );
                };
                globals.bridge = Some(PathBuf::from(val));
                idx += 2;
            }
            _ if arg.starts_with("--bridge=") => {
                globals.bridge = Some(PathBuf::from(&arg["--bridge=".len()..]));
                idx += 1;
            }
            "--source" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        "Missing value for --source",
                    );
                };
                globals.source = Some(PathBuf::from(val));
                idx += 2;
            }
            _ if arg.starts_with("--source=") => {
                globals.source = Some(PathBuf::from(&arg["--source=".len()..]));
                idx += 1;
            }
            "--template" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        "Missing value for --template",
                    );
                };
                globals.template = Some(PathBuf::from(val));
                idx += 2;
            }
            _ if arg.starts_with("--template=") => {
                globals.template = Some(PathBuf::from(&arg["--template=".len()..]));
                idx += 1;
            }
            "--backend" | "-b" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        "Missing value for --backend",
                    );
                };
                let Some(parsed) = parse_backend_value(val) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid backend '{val}' (expected egui, svet, or ask)"),
                    );
                };
                globals.backend = Some(parsed);
                idx += 2;
            }
            _ if arg.starts_with("--backend=") => {
                let val = &arg["--backend=".len()..];
                let Some(parsed) = parse_backend_value(val) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid backend '{val}' (expected egui, svet, or ask)"),
                    );
                };
                globals.backend = Some(parsed);
                idx += 1;
            }
            "--platform" | "-p" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        "Missing value for --platform",
                    );
                };
                let Some(parsed) = parse_platform_value(val) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid platform '{val}' (expected desktop, ios, or android)"),
                    );
                };
                globals.platform = Some(parsed);
                idx += 2;
            }
            _ if arg.starts_with("--platform=") => {
                let val = &arg["--platform=".len()..];
                let Some(parsed) = parse_platform_value(val) else {
                    return write_cli_error(
                        &mut stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid platform '{val}' (expected desktop, ios, or android)"),
                    );
                };
                globals.platform = Some(parsed);
                idx += 1;
            }
            _ if arg.starts_with('-') => {
                return write_cli_error(
                    &mut stderr,
                    EXIT_USAGE_ERROR,
                    &format!("Unknown global flag: {arg}"),
                );
            }
            _ => break,
        }
    }

    let Some(command) = args.get(idx) else {
        let _ = write!(stdout, "{}", root_help_text());
        return EXIT_OK;
    };
    let rest = &args[idx + 1..];

    match command.as_str() {
        "opencli" => cmd_opencli(rest, &mut stdout, &mut stderr),
        "list" => cmd_list(rest, &mut globals, &mut stdout, &mut stderr),
        "search" => cmd_search(rest, &mut globals, &mut stdin, &mut stdout, &mut stderr),
        "execute" => cmd_execute(rest, &mut globals, &mut stdin, &mut stdout, &mut stderr),
        "mcp" => cmd_mcp(rest, &globals, stdin, stdout, &mut stderr),
        other => {
            let Some(entry) = find_catalog_command(other) else {
                return write_cli_error(
                    &mut stderr,
                    EXIT_USAGE_ERROR,
                    &format!("Unknown command: {other}"),
                );
            };
            cmd_catalog_tool(
                entry,
                rest,
                &mut globals,
                &mut stdin,
                &mut stdout,
                &mut stderr,
            )
        }
    }
}

fn find_catalog_command(name: &str) -> Option<&'static CatalogEntry> {
    if let Some(exact) = protocol::find_catalog_entry(name) {
        return Some(exact);
    }
    let normalized = opencli::to_kebab_case(name);
    protocol::all_catalog_entries()
        .iter()
        .find(|entry| opencli::to_kebab_case(&entry.name) == normalized)
}

fn cmd_opencli<W: Write, E: Write>(args: &[String], stdout: &mut W, stderr: &mut E) -> i32 {
    let mut output_path: Option<PathBuf> = None;
    let mut check_path: Option<PathBuf> = None;
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--help" | "-h" => {
                let _ = writeln!(
                    stdout,
                    "Usage: forma-cli opencli [--output <path> | --check <path>]"
                );
                return EXIT_OK;
            }
            "--output" | "-o" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing path for --output");
                };
                output_path = Some(PathBuf::from(val));
                idx += 2;
            }
            arg if arg.starts_with("--output=") => {
                output_path = Some(PathBuf::from(&arg["--output=".len()..]));
                idx += 1;
            }
            "--check" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing path for --check");
                };
                check_path = Some(PathBuf::from(val));
                idx += 2;
            }
            arg if arg.starts_with("--check=") => {
                check_path = Some(PathBuf::from(&arg["--check=".len()..]));
                idx += 1;
            }
            other => {
                return write_cli_error(
                    stderr,
                    EXIT_USAGE_ERROR,
                    &format!("Unknown opencli option: {other}"),
                );
            }
        }
    }

    if output_path.is_some() && check_path.is_some() {
        return write_cli_error(
            stderr,
            EXIT_USAGE_ERROR,
            "--output and --check cannot be combined",
        );
    }

    let generated = opencli::opencli_document_pretty();
    if let Some(path) = output_path {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return write_cli_error(stderr, EXIT_EXEC_ERROR, &e.to_string());
        }
        if let Err(e) = std::fs::write(&path, generated.as_bytes()) {
            return write_cli_error(stderr, EXIT_EXEC_ERROR, &e.to_string());
        }
        let _ = writeln!(
            stdout,
            "{}",
            json!({ "written": path.display().to_string() })
        );
        return EXIT_OK;
    }

    if let Some(path) = check_path {
        let existing = match std::fs::read_to_string(&path) {
            Ok(s) => s.replace("\r\n", "\n"),
            Err(e) => {
                return write_cli_error(
                    stderr,
                    EXIT_EXEC_ERROR,
                    &format!("Cannot read {}: {e}", path.display()),
                );
            }
        };
        if existing == generated {
            let _ = writeln!(
                stdout,
                "{}",
                json!({ "ok": true, "path": path.display().to_string() })
            );
            return EXIT_OK;
        }
        return write_cli_error(
            stderr,
            EXIT_EXEC_ERROR,
            &format!(
                "{} is out of date with generated OpenCLI spec",
                path.display()
            ),
        );
    }

    let _ = write!(stdout, "{generated}");
    EXIT_OK
}

fn cmd_list<W: Write, E: Write>(
    args: &[String],
    globals: &mut GlobalOptions,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let mut domain: Option<String> = None;
    let mut target: Option<String> = None;
    let mut read_only: Option<bool> = None;
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = &args[idx];
        if let Some(consumed) = consume_trailing_global(arg, args.get(idx + 1), globals, stderr) {
            match consumed {
                Ok(n) => {
                    idx += n;
                    continue;
                }
                Err(code) => return code,
            }
        }
        match arg.as_str() {
            "--help" | "-h" => {
                let _ = writeln!(
                    stdout,
                    "Usage: forma-cli list [--domain project|design|runtime|ui] [--target studio|embedded] [--read-only [true|false]] [--compact]"
                );
                return EXIT_OK;
            }
            "--domain" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --domain");
                };
                domain = Some(val.clone());
                idx += 2;
            }
            _ if arg.starts_with("--domain=") => {
                domain = Some(arg["--domain=".len()..].to_owned());
                idx += 1;
            }
            "--target" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --target");
                };
                target = Some(val.clone());
                idx += 2;
            }
            _ if arg.starts_with("--target=") => {
                target = Some(arg["--target=".len()..].to_owned());
                idx += 1;
            }
            "--read-only" | "--readOnly" => match parse_optional_bool_next(args, idx) {
                Ok((b, consumed)) => {
                    read_only = Some(b);
                    idx += consumed;
                }
                Err(msg) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &msg),
            },
            _ if arg.starts_with("--read-only=") || arg.starts_with("--readOnly=") => {
                let (_, val) = arg.split_once('=').unwrap_or(("", ""));
                let Ok(b) = parse_bool_str(val) else {
                    return write_cli_error(
                        stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid boolean: {val}"),
                    );
                };
                read_only = Some(b);
                idx += 1;
            }
            other => {
                return write_cli_error(
                    stderr,
                    EXIT_USAGE_ERROR,
                    &format!("Unknown list option: {other}"),
                );
            }
        }
    }

    let mut search_args = Map::new();
    search_args.insert("includeSchema".into(), json!(false));
    search_args.insert("limit".into(), json!(1000));
    if let Some(d) = domain {
        search_args.insert("domain".into(), json!(d));
    }
    if let Some(t) = target {
        search_args.insert("target".into(), json!(t));
    }
    if let Some(ro) = read_only {
        search_args.insert("readOnly".into(), json!(ro));
    }

    match code_mode::search_tools(Some(&Value::Object(search_args))) {
        Ok(res) => write_json_output(stdout, stderr, &res, globals.compact),
        Err(err) => write_cli_error(stderr, EXIT_USAGE_ERROR, &err),
    }
}

fn cmd_search<R: BufRead, W: Write, E: Write>(
    args: &[String],
    globals: &mut GlobalOptions,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let mut payload = Map::new();
    let mut names_acc: Vec<String> = Vec::new();
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = &args[idx];
        if let Some(consumed) = consume_trailing_global(arg, args.get(idx + 1), globals, stderr) {
            match consumed {
                Ok(n) => {
                    idx += n;
                    continue;
                }
                Err(code) => return code,
            }
        }
        match arg.as_str() {
            "--help" | "-h" => {
                let _ = writeln!(
                    stdout,
                    "Usage: forma-cli search [--query <text>] [--name <tool>] [--names <a,b>] [--domain <d>] [--target <t>] [--read-only] [--no-schema] [--limit <n>] [--json <obj|@file|->]"
                );
                return EXIT_OK;
            }
            "--json" => {
                let Some(spec) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --json");
                };
                match load_json_object_spec(spec, stdin) {
                    Ok(obj) => {
                        for (k, v) in obj {
                            payload.insert(k, v);
                        }
                    }
                    Err(msg) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &msg),
                }
                idx += 2;
            }
            _ if arg.starts_with("--json=") => {
                let spec = &arg["--json=".len()..];
                match load_json_object_spec(spec, stdin) {
                    Ok(obj) => {
                        for (k, v) in obj {
                            payload.insert(k, v);
                        }
                    }
                    Err(msg) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &msg),
                }
                idx += 1;
            }
            "--query" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --query");
                };
                payload.insert("query".into(), json!(val));
                idx += 2;
            }
            _ if arg.starts_with("--query=") => {
                payload.insert("query".into(), json!(&arg["--query=".len()..]));
                idx += 1;
            }
            "--name" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --name");
                };
                payload.insert("name".into(), json!(val));
                idx += 2;
            }
            _ if arg.starts_with("--name=") => {
                payload.insert("name".into(), json!(&arg["--name=".len()..]));
                idx += 1;
            }
            "--names" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --names");
                };
                names_acc.extend(
                    val.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                );
                idx += 2;
            }
            _ if arg.starts_with("--names=") => {
                let val = &arg["--names=".len()..];
                names_acc.extend(
                    val.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                );
                idx += 1;
            }
            "--domain" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --domain");
                };
                payload.insert("domain".into(), json!(val));
                idx += 2;
            }
            _ if arg.starts_with("--domain=") => {
                payload.insert("domain".into(), json!(&arg["--domain=".len()..]));
                idx += 1;
            }
            "--target" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --target");
                };
                payload.insert("target".into(), json!(val));
                idx += 2;
            }
            _ if arg.starts_with("--target=") => {
                payload.insert("target".into(), json!(&arg["--target=".len()..]));
                idx += 1;
            }
            "--read-only" | "--readOnly" => match parse_optional_bool_next(args, idx) {
                Ok((b, consumed)) => {
                    payload.insert("readOnly".into(), json!(b));
                    idx += consumed;
                }
                Err(msg) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &msg),
            },
            _ if arg.starts_with("--read-only=") || arg.starts_with("--readOnly=") => {
                let (_, val) = arg.split_once('=').unwrap_or(("", ""));
                let Ok(b) = parse_bool_str(val) else {
                    return write_cli_error(
                        stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid boolean: {val}"),
                    );
                };
                payload.insert("readOnly".into(), json!(b));
                idx += 1;
            }
            "--no-schema" => {
                payload.insert("includeSchema".into(), json!(false));
                idx += 1;
            }
            "--limit" => {
                let Some(val) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --limit");
                };
                let Ok(n) = val.parse::<u64>() else {
                    return write_cli_error(
                        stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid integer: {val}"),
                    );
                };
                payload.insert("limit".into(), json!(n));
                idx += 2;
            }
            _ if arg.starts_with("--limit=") => {
                let val = &arg["--limit=".len()..];
                let Ok(n) = val.parse::<u64>() else {
                    return write_cli_error(
                        stderr,
                        EXIT_USAGE_ERROR,
                        &format!("Invalid integer: {val}"),
                    );
                };
                payload.insert("limit".into(), json!(n));
                idx += 1;
            }
            other => {
                return write_cli_error(
                    stderr,
                    EXIT_USAGE_ERROR,
                    &format!("Unknown search option: {other}"),
                );
            }
        }
    }

    if !names_acc.is_empty() {
        payload.insert("names".into(), json!(names_acc));
    }

    match code_mode::search_tools(Some(&Value::Object(payload))) {
        Ok(res) => write_json_output(stdout, stderr, &res, globals.compact),
        Err(err) => write_cli_error(stderr, EXIT_USAGE_ERROR, &err),
    }
}

fn cmd_execute<R: BufRead, W: Write, E: Write>(
    args: &[String],
    globals: &mut GlobalOptions,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let mut json_spec: Option<String> = None;
    let mut idx = 0usize;
    while idx < args.len() {
        let arg = &args[idx];
        if let Some(consumed) = consume_trailing_global(arg, args.get(idx + 1), globals, stderr) {
            match consumed {
                Ok(n) => {
                    idx += n;
                    continue;
                }
                Err(code) => return code,
            }
        }
        match arg.as_str() {
            "--help" | "-h" => {
                let _ = writeln!(
                    stdout,
                    "Usage: forma-cli execute [--json <object|@file|->] (defaults to reading pipeline JSON from stdin)"
                );
                return EXIT_OK;
            }
            "--json" => {
                let Some(spec) = args.get(idx + 1) else {
                    return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --json");
                };
                json_spec = Some(spec.clone());
                idx += 2;
            }
            _ if arg.starts_with("--json=") => {
                json_spec = Some(arg["--json=".len()..].to_owned());
                idx += 1;
            }
            other => {
                return write_cli_error(
                    stderr,
                    EXIT_USAGE_ERROR,
                    &format!("Unknown execute option: {other}"),
                );
            }
        }
    }

    let spec = json_spec.unwrap_or_else(|| "-".to_owned());
    let payload = match load_json_object_spec(&spec, stdin) {
        Ok(obj) => Value::Object(obj),
        Err(msg) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &msg),
    };

    let mut server = match build_server(globals, ServerMode::Code) {
        Ok(server) => server,
        Err(err) => return write_cli_error(stderr, EXIT_EXEC_ERROR, &err),
    };

    match server.invoke_code_mode_execute(Some(&payload)) {
        Ok(result) => write_json_output(stdout, stderr, &result, globals.compact),
        Err(err) => write_cli_error(stderr, EXIT_EXEC_ERROR, &err),
    }
}

fn cmd_mcp<R: BufRead, W: Write, E: Write>(
    args: &[String],
    globals: &GlobalOptions,
    stdin: R,
    stdout: W,
    stderr: &mut E,
) -> i32 {
    let mut mode = ServerMode::from_environment();
    let mut help_stdout = stdout;
    for arg in args {
        match arg.as_str() {
            "--help" | "-h" => {
                let _ = writeln!(
                    help_stdout,
                    "Usage: forma-cli mcp [--code-mode | --legacy-tools]"
                );
                return EXIT_OK;
            }
            "--code-mode" => mode = ServerMode::Code,
            "--legacy-tools" | "--all-tools" => mode = ServerMode::LegacyTools,
            other => {
                return write_cli_error(
                    stderr,
                    EXIT_USAGE_ERROR,
                    &format!("Unknown mcp option: {other}"),
                );
            }
        }
    }

    let mut server = match build_server(globals, mode) {
        Ok(server) => server,
        Err(err) => return write_cli_error(stderr, EXIT_EXEC_ERROR, &err),
    };
    if let Err(err) = server.serve_io(stdin, help_stdout) {
        return write_cli_error(stderr, EXIT_EXEC_ERROR, &err.to_string());
    }
    EXIT_OK
}

fn cmd_catalog_tool<R: BufRead, W: Write, E: Write>(
    entry: &'static CatalogEntry,
    args: &[String],
    globals: &mut GlobalOptions,
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
) -> i32 {
    let props = entry
        .input_schema
        .get("properties")
        .and_then(Value::as_object);
    let mut obj = Map::new();
    let mut idx = 0usize;

    while idx < args.len() {
        let arg = &args[idx];
        if let Some(consumed) = consume_trailing_global(arg, args.get(idx + 1), globals, stderr) {
            match consumed {
                Ok(n) => {
                    idx += n;
                    continue;
                }
                Err(code) => return code,
            }
        }

        if arg == "--help" || arg == "-h" {
            let _ = write!(stdout, "{}", tool_help_text(entry));
            return EXIT_OK;
        }
        if arg == "--json" {
            let Some(spec) = args.get(idx + 1) else {
                return write_cli_error(stderr, EXIT_USAGE_ERROR, "Missing value for --json");
            };
            match load_json_object_spec(spec, stdin) {
                Ok(parsed) => {
                    for (k, v) in parsed {
                        obj.insert(k, v);
                    }
                }
                Err(msg) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &msg),
            }
            idx += 2;
            continue;
        }
        if let Some(spec) = arg.strip_prefix("--json=") {
            match load_json_object_spec(spec, stdin) {
                Ok(parsed) => {
                    for (k, v) in parsed {
                        obj.insert(k, v);
                    }
                }
                Err(msg) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &msg),
            }
            idx += 1;
            continue;
        }

        let Some(long_body) = arg.strip_prefix("--") else {
            return write_cli_error(
                stderr,
                EXIT_USAGE_ERROR,
                &format!("Unexpected positional argument '{arg}' for {}", entry.name),
            );
        };

        let (flag_name, inline_val) = match long_body.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (long_body, None),
        };

        if let Some(prop_map) = props {
            if let Some((prop_name, schema)) = match_property(prop_map, flag_name) {
                if is_boolean_schema(schema) {
                    if let Some(raw) = inline_val {
                        let Ok(b) = parse_bool_str(raw) else {
                            return write_cli_error(
                                stderr,
                                EXIT_USAGE_ERROR,
                                &format!("Invalid boolean '{raw}' for --{flag_name}"),
                            );
                        };
                        obj.insert(prop_name.to_owned(), Value::Bool(b));
                        idx += 1;
                    } else if let Some(next) = args.get(idx + 1)
                        && let Ok(b) = parse_bool_str(next)
                    {
                        obj.insert(prop_name.to_owned(), Value::Bool(b));
                        idx += 2;
                    } else {
                        obj.insert(prop_name.to_owned(), Value::Bool(true));
                        idx += 1;
                    }
                    continue;
                }

                let raw_value = if let Some(raw) = inline_val {
                    idx += 1;
                    raw
                } else {
                    let Some(next) = args.get(idx + 1) else {
                        return write_cli_error(
                            stderr,
                            EXIT_USAGE_ERROR,
                            &format!("Missing value for --{flag_name}"),
                        );
                    };
                    idx += 2;
                    next.as_str()
                };

                match coerce_cli_value(prop_name, schema, raw_value) {
                    Ok(coerced) => {
                        obj.insert(prop_name.to_owned(), coerced);
                        continue;
                    }
                    Err(err) => return write_cli_error(stderr, EXIT_USAGE_ERROR, &err),
                }
            }

            if inline_val.is_none()
                && let Some(negated) = flag_name.strip_prefix("no-")
                && let Some((prop_name, schema)) = match_property(prop_map, negated)
                && is_boolean_schema(schema)
            {
                obj.insert(prop_name.to_owned(), Value::Bool(false));
                idx += 1;
                continue;
            }
        }

        return write_cli_error(
            stderr,
            EXIT_USAGE_ERROR,
            &format!("Unknown option --{flag_name} for {}", entry.name),
        );
    }

    let mut server = match build_server(globals, ServerMode::Code) {
        Ok(server) => server,
        Err(err) => return write_cli_error(stderr, EXIT_EXEC_ERROR, &err),
    };

    match server.invoke_catalog_tool(&entry.name, Some(&Value::Object(obj))) {
        Ok(res) => write_json_output(stdout, stderr, &res, globals.compact),
        Err(ToolError::Execution(err)) => write_cli_error(stderr, EXIT_EXEC_ERROR, &err),
        Err(ToolError::UnknownTool(name)) => write_cli_error(
            stderr,
            EXIT_USAGE_ERROR,
            &format!("Unknown command: {name}"),
        ),
    }
}

fn build_server(globals: &GlobalOptions, mode: ServerMode) -> Result<McpServer, String> {
    let app = build_app(
        globals.source.as_ref(),
        globals.template.as_ref(),
        globals.backend,
        globals.platform,
    )?;
    let bridge = build_bridge(globals.bridge.as_ref())?;
    Ok(McpServer::with_mode(bridge, app, mode))
}

fn consume_trailing_global<E: Write>(
    arg: &str,
    next: Option<&String>,
    globals: &mut GlobalOptions,
    stderr: &mut E,
) -> Option<Result<usize, i32>> {
    match arg {
        "--compact" => {
            globals.compact = true;
            Some(Ok(1))
        }
        "--bridge" => match next {
            Some(val) => {
                globals.bridge = Some(PathBuf::from(val));
                Some(Ok(2))
            }
            None => Some(Err(write_cli_error(
                stderr,
                EXIT_USAGE_ERROR,
                "Missing value for --bridge",
            ))),
        },
        _ if arg.starts_with("--bridge=") => {
            globals.bridge = Some(PathBuf::from(&arg["--bridge=".len()..]));
            Some(Ok(1))
        }
        _ => None,
    }
}

fn match_property<'a>(
    props: &'a Map<String, Value>,
    flag_name: &str,
) -> Option<(&'a str, &'a Value)> {
    if let Some((k, v)) = props.get_key_value(flag_name) {
        return Some((k.as_str(), v));
    }
    let normalized = opencli::to_kebab_case(flag_name);
    props
        .iter()
        .find(|(k, _)| opencli::to_kebab_case(k) == normalized)
        .map(|(k, v)| (k.as_str(), v))
}

fn is_boolean_schema(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("boolean")
}

fn coerce_cli_value(prop_name: &str, schema: &Value, raw: &str) -> Result<Value, String> {
    if let Some(variants) = schema.get("anyOf").and_then(Value::as_array) {
        let allows_null = variants
            .iter()
            .any(|v| v.get("type").and_then(Value::as_str) == Some("null"));
        if allows_null && raw == "null" {
            return Ok(Value::Null);
        }
        for variant in variants {
            if variant.get("type").and_then(Value::as_str) == Some("null") {
                continue;
            }
            if let Ok(parsed) = coerce_cli_value(prop_name, variant, raw) {
                return Ok(parsed);
            }
        }
        return Err(format!("Invalid value '{raw}' for --{prop_name}"));
    }

    match schema.get("type").and_then(Value::as_str) {
        Some("string") => Ok(Value::String(raw.to_owned())),
        Some("boolean") => parse_bool_str(raw)
            .map(Value::Bool)
            .map_err(|_| format!("Invalid boolean '{raw}' for --{prop_name}")),
        Some("integer") => raw
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| format!("Invalid integer '{raw}' for --{prop_name}")),
        Some("number") => raw
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| format!("Invalid number '{raw}' for --{prop_name}")),
        Some("object") => {
            let text = if let Some(path) = raw.strip_prefix('@') {
                std::fs::read_to_string(path)
                    .map_err(|e| format!("Cannot read JSON file '{path}': {e}"))?
            } else {
                raw.to_owned()
            };
            let parsed: Value = serde_json::from_str(&text)
                .map_err(|e| format!("Invalid JSON object for --{prop_name}: {e}"))?;
            if parsed.is_object() {
                Ok(parsed)
            } else {
                Err(format!("Argument --{prop_name} requires a JSON object"))
            }
        }
        None => Ok(coerce_scalar(raw)),
        Some(other) => Err(format!(
            "Unsupported schema type '{other}' for --{prop_name}"
        )),
    }
}

fn coerce_scalar(raw: &str) -> Value {
    match raw {
        "null" => Value::Null,
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => {
            if let Ok(i) = raw.parse::<i64>() {
                return Value::from(i);
            }
            if let Ok(f) = raw.parse::<f64>()
                && f.is_finite()
                && let Some(num) = serde_json::Number::from_f64(f)
            {
                return Value::Number(num);
            }
            Value::String(raw.to_owned())
        }
    }
}

fn load_json_object_spec<R: BufRead>(
    spec: &str,
    stdin: &mut R,
) -> Result<Map<String, Value>, String> {
    let raw = if spec == "-" {
        let mut buf = String::new();
        stdin
            .read_to_string(&mut buf)
            .map_err(|e| format!("Failed reading JSON from stdin: {e}"))?;
        buf
    } else if let Some(path) = spec.strip_prefix('@') {
        std::fs::read_to_string(path).map_err(|e| format!("Cannot read JSON file '{path}': {e}"))?
    } else {
        spec.to_owned()
    };

    let parsed: Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid JSON payload: {e}"))?;
    let Some(map) = parsed.as_object() else {
        return Err("JSON payload must be an object".into());
    };
    Ok(map.clone())
}

fn parse_optional_bool_next(args: &[String], idx: usize) -> Result<(bool, usize), String> {
    if let Some(next) = args.get(idx + 1)
        && !next.starts_with('-')
    {
        return parse_bool_str(next)
            .map(|b| (b, 2))
            .map_err(|_| format!("Invalid boolean '{next}'"));
    }
    Ok((true, 1))
}

fn parse_bool_str(raw: &str) -> Result<bool, ()> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(()),
    }
}

fn write_json_output<W: Write, E: Write>(
    stdout: &mut W,
    stderr: &mut E,
    value: &Value,
    compact: bool,
) -> i32 {
    let encoded = if compact {
        serde_json::to_string(value)
    } else {
        serde_json::to_string_pretty(value)
    };
    match encoded {
        Ok(text) => {
            let _ = writeln!(stdout, "{text}");
            EXIT_OK
        }
        Err(err) => write_cli_error(stderr, EXIT_EXEC_ERROR, &err.to_string()),
    }
}

fn write_cli_error<E: Write>(stderr: &mut E, code: i32, message: &str) -> i32 {
    let _ = writeln!(stderr, "{}", json!({ "error": message }));
    code
}

fn root_help_text() -> String {
    format!(
        "Forma CLI {} (OpenCLI {})\n\n\
         Usage:\n  \
           forma-cli [global-options] <command> [command-options]\n\n\
         Built-in commands:\n  \
           opencli               Print, write (--output), or verify (--check) OpenCLI 0.1 spec\n  \
           list                  List all 62 Studio & Runtime commands\n  \
           search                Search tools & schemas (Code Mode discovery)\n  \
           execute               Execute a Code Mode multi-step pipeline (--json / stdin)\n  \
           mcp                   Start MCP stdio server (--code-mode default, --legacy-tools for all 62)\n  \
           <tool>                Run any of the 62 Studio/Runtime tools directly (snake_case or kebab-case)\n\n\
         Global options:\n  \
           --bridge <path>       Path to .forma/bridge.json\n  \
           --source <path>       Initial .ui scene file for embedded Runtime\n  \
           --template <path>     Initial .ui component template\n  \
           --backend, -b <name>  egui | svet | ask\n  \
           --platform, -p <name> desktop | ios | android\n  \
           --compact             Compact single-line JSON output\n",
        env!("CARGO_PKG_VERSION"),
        opencli::OPENCLI_VERSION
    )
}

fn tool_help_text(entry: &CatalogEntry) -> String {
    let mut out = format!(
        "{} ({}, {})\n{}\n\nOptions:\n",
        entry.name, entry.domain, entry.target, entry.description
    );
    if let Some(props) = entry
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
    {
        let required = protocol::required_arguments(entry);
        for name in props.keys() {
            let kebab = opencli::to_kebab_case(name);
            let req_tag = if required.iter().any(|r| r == name) {
                " (required)"
            } else {
                ""
            };
            if kebab != *name {
                out.push_str(&format!("  --{kebab}, --{name}{req_tag}\n"));
            } else {
                out.push_str(&format!("  --{name}{req_tag}\n"));
            }
        }
    }
    out.push_str("  --json <obj|@file|->\n  --bridge <path>\n  --compact\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn exec_cli(args: &[&str], stdin_data: &str) -> (i32, String, String) {
        let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_cli(
            &owned,
            Cursor::new(stdin_data.as_bytes()),
            &mut out,
            &mut err,
        );
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn cli_runs_list_search_opencli_and_embedded_runtime_commands() {
        let (code, out, err) = exec_cli(&["opencli"], "");
        assert_eq!(code, EXIT_OK, "stderr: {err}");
        let doc: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(doc["opencli"], "0.1");
        assert_eq!(doc["commands"].as_array().unwrap().len(), 67);

        let (code, out, err) = exec_cli(&["list", "--target", "embedded", "--compact"], "");
        assert_eq!(code, EXIT_OK, "stderr: {err}");
        let list: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(list["returned"], 12);

        let (code, out, err) = exec_cli(&["search", "--query", "snapshot", "--no-schema"], "");
        assert_eq!(code, EXIT_OK, "stderr: {err}");
        let found: Value = serde_json::from_str(&out).unwrap();
        let names: Vec<&str> = found["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        // Both snapshot surfaces answer to the same word: the Studio artboard and the embedded
        // runtime scene.
        assert!(
            names.contains(&"ui_render_snapshot"),
            "runtime snapshot tool: {names:?}"
        );
        assert!(
            names.contains(&"preview_snapshot"),
            "studio snapshot tool: {names:?}"
        );

        let (code, out, err) = exec_cli(&["ui-click", "--key", "first", "--compact"], "");
        assert_eq!(code, EXIT_OK, "stderr: {err}");
        let clicked: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(clicked["clicksAfter"], 1);
    }

    #[test]
    fn cli_execute_supports_json_stdin_and_exit_codes() {
        let pipeline = json!({
            "steps": [
                { "tool": "ui_status", "as": "before" },
                { "tool": "ui_click", "args": { "key": "first" }, "as": "clicked" }
            ],
            "return": {
                "beforeClicks": "$before.totalClicks",
                "afterClicks": "$clicked.clicksAfter"
            }
        });
        let (code, out, err) = exec_cli(&["execute", "--compact"], &pipeline.to_string());
        assert_eq!(code, EXIT_OK, "stderr: {err}");
        let res: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(res["result"]["beforeClicks"], 0);
        assert_eq!(res["result"]["afterClicks"], 1);

        // Unknown command and unknown flag return exit code 2.
        let (code, _, _) = exec_cli(&["not-a-command"], "");
        assert_eq!(code, EXIT_USAGE_ERROR);
        let (code, _, _) = exec_cli(&["ui_status", "--bogus"], "");
        assert_eq!(code, EXIT_USAGE_ERROR);

        // Missing bridge returns exit code 1.
        let (code, _, _) = exec_cli(&["--bridge", "/nonexistent/bridge.json", "ide_status"], "");
        assert_eq!(code, EXIT_EXEC_ERROR);
    }

    #[test]
    fn cli_supports_json_merge_and_boolean_negation() {
        let (code, out, err) = exec_cli(
            &[
                "ui_events",
                "--json",
                "{\"clear\":false}",
                "--no-clear",
                "--compact",
            ],
            "",
        );
        assert_eq!(code, EXIT_OK, "stderr: {err}");
        let res: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(res["events"], json!([]));

        let (code, out, _) = exec_cli(&["ui_status", "--help"], "");
        assert_eq!(code, EXIT_OK);
        assert!(out.contains("ui_status"));
    }
}
