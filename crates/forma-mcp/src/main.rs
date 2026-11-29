use forma::mcp::McpApp;
use forma_mcp::bridge::Bridge;
use forma_mcp::{McpServer, ServerMode, cli, opencli};
use std::error::Error;
use std::io;
use std::process::ExitCode;

#[derive(Debug, Default, PartialEq, Eq)]
struct CliArgs {
    source_path: Option<String>,
    template_path: Option<String>,
    backend: Option<&'static str>,
    platform: Option<&'static str>,
    mode: Option<ServerMode>,
    action: MainAction,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum MainAction {
    #[default]
    ServeMcp,
    RunOpenCli(Vec<String>),
    RunCli(Vec<String>),
    ShowHelp,
    ShowVersion,
}

fn parse_cli_args(args: impl IntoIterator<Item = String>) -> CliArgs {
    let raw: Vec<String> = args.into_iter().collect();
    if let Some(first) = raw.first() {
        match first.as_str() {
            "--opencli" | "opencli" => {
                let mut forwarded = Vec::with_capacity(raw.len());
                forwarded.push("opencli".to_owned());
                forwarded.extend(raw.iter().skip(1).cloned());
                return CliArgs {
                    action: MainAction::RunOpenCli(forwarded),
                    ..CliArgs::default()
                };
            }
            "cli" => {
                return CliArgs {
                    action: MainAction::RunCli(raw.into_iter().skip(1).collect()),
                    ..CliArgs::default()
                };
            }
            _ => {}
        }
    }

    let mut positional = Vec::new();
    let mut backend = None;
    let mut platform = None;
    let mut mode = None;
    let mut iter = raw.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--mcp" | "mcp" => {}
            "--help" | "-h" => {
                return CliArgs {
                    action: MainAction::ShowHelp,
                    ..CliArgs::default()
                };
            }
            "--version" | "-V" => {
                return CliArgs {
                    action: MainAction::ShowVersion,
                    ..CliArgs::default()
                };
            }
            "--code-mode" => mode = Some(ServerMode::Code),
            "--legacy-tools" | "--all-tools" => mode = Some(ServerMode::LegacyTools),
            "--egui" => backend = Some("egui"),
            "--svet" => backend = Some("svet"),
            "--ask" | "--choose-backend" => backend = Some("ask"),
            "--desktop" => platform = Some("desktop"),
            "--ios" => platform = Some("ios"),
            "--android" => platform = Some("android"),
            "--backend" | "-b" => {
                if let Some(next) = iter.next()
                    && let Some(parsed) = cli::parse_backend_value(&next)
                {
                    backend = Some(parsed);
                }
            }
            "--platform" | "-p" => {
                if let Some(next) = iter.next()
                    && let Some(parsed) = cli::parse_platform_value(&next)
                {
                    platform = Some(parsed);
                }
            }
            _ if arg.starts_with("--backend=") => {
                if let Some(parsed) = cli::parse_backend_value(&arg["--backend=".len()..]) {
                    backend = Some(parsed);
                }
            }
            _ if arg.starts_with("--platform=") => {
                if let Some(parsed) = cli::parse_platform_value(&arg["--platform=".len()..]) {
                    platform = Some(parsed);
                }
            }
            _ => positional.push(arg),
        }
    }
    let mut positional = positional.into_iter();
    CliArgs {
        source_path: positional.next(),
        template_path: positional.next(),
        backend,
        platform,
        mode,
        action: MainAction::ServeMcp,
    }
}

fn build_app(args: &CliArgs) -> Result<McpApp, Box<dyn Error>> {
    let mut app = if let Some(ref source_path) = args.source_path {
        let source = std::fs::read_to_string(source_path)?;
        let template = match args.template_path {
            Some(ref path) => std::fs::read_to_string(path)?,
            None => forma::BUTTON_COMPONENT.to_owned(),
        };
        let runtime = forma::Runtime::from_sources(&source, &template)
            .map_err(|error| io::Error::other(error.to_string()))?;
        McpApp::from_runtime(runtime, source, template)
    } else {
        McpApp::new()
    };

    if let Some(backend) = args.backend {
        app.backend = backend.to_owned();
    }
    if let Some(platform) = args.platform {
        app.platform = platform.to_owned();
    }
    app.runtime
        .set_svet_document_scheduling(app.backend == "svet");
    Ok(app)
}

fn main() -> ExitCode {
    let args = parse_cli_args(std::env::args().skip(1));
    match args.action {
        MainAction::ShowHelp => {
            println!(
                "Forma MCP Server {} (OpenCLI {})\n\n\
                 Usage:\n  \
                   forma-mcp [--code-mode | --legacy-tools] [--egui|--svet|--ask] [--desktop|--ios|--android] [scene.ui [template.ui]]\n  \
                   forma-mcp --opencli [--output <path> | --check <path>]\n  \
                   forma-mcp cli <subcommand> [options]\n\n\
                 Environment:\n  \
                   FORMA_MCP_MODE=code|tools   Default is 'code' (search + execute); 'tools' lists all 57 tools\n  \
                   FORMA_MCP_BRIDGE=<path>     Override .forma/bridge.json path",
                env!("CARGO_PKG_VERSION"),
                opencli::OPENCLI_VERSION
            );
            ExitCode::SUCCESS
        }
        MainAction::ShowVersion => {
            println!("forma-mcp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        MainAction::RunOpenCli(cli_args) | MainAction::RunCli(cli_args) => {
            let stdin = io::stdin();
            let stdout = io::stdout();
            let stderr = io::stderr();
            let code = cli::run_cli(&cli_args, stdin.lock(), stdout.lock(), stderr.lock());
            ExitCode::from(u8::try_from(code).unwrap_or(1))
        }
        MainAction::ServeMcp => {
            let mode = args.mode.unwrap_or_else(ServerMode::from_environment);
            let app = match build_app(&args) {
                Ok(app) => app,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let bridge = match Bridge::from_environment() {
                Ok(bridge) => bridge,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            if let Err(err) =
                McpServer::with_mode(bridge, app, mode).serve_io(io::stdin().lock(), io::stdout())
            {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str]) -> CliArgs {
        parse_cli_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn parses_optional_ui_paths_backend_and_platform_flags() {
        assert_eq!(cli(&[]), CliArgs::default());
        assert_eq!(
            cli(&["--mcp", "--svet", "--ios", "a.ui", "b.ui", "ignored.ui"]),
            CliArgs {
                source_path: Some("a.ui".into()),
                template_path: Some("b.ui".into()),
                backend: Some("svet"),
                platform: Some("ios"),
                mode: None,
                action: MainAction::ServeMcp,
            }
        );
        assert_eq!(
            cli(&[
                "mcp",
                "--backend",
                "egui",
                "-p",
                "pixel",
                "--backend=ask",
                "--platform=desktop",
                "--legacy-tools",
                "scene.ui",
            ]),
            CliArgs {
                source_path: Some("scene.ui".into()),
                template_path: None,
                backend: Some("ask"),
                platform: Some("desktop"),
                mode: Some(ServerMode::LegacyTools),
                action: MainAction::ServeMcp,
            }
        );
        assert_eq!(
            cli(&["--backend", "nope", "-p", "nope", "--code-mode", "scene.ui"]),
            CliArgs {
                source_path: Some("scene.ui".into()),
                template_path: None,
                backend: None,
                platform: None,
                mode: Some(ServerMode::Code),
                action: MainAction::ServeMcp,
            }
        );
        assert_eq!(
            cli(&["--opencli", "--check", "protocol/opencli.json"]),
            CliArgs {
                action: MainAction::RunOpenCli(vec![
                    "opencli".into(),
                    "--check".into(),
                    "protocol/opencli.json".into(),
                ]),
                ..CliArgs::default()
            }
        );
        assert_eq!(
            cli(&["cli", "ui-status", "--compact"]),
            CliArgs {
                action: MainAction::RunCli(vec!["ui-status".into(), "--compact".into()]),
                ..CliArgs::default()
            }
        );
    }
}
