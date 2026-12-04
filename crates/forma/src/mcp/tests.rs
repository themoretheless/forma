use super::*;

#[test]
fn mcp_initializes_and_lists_tools() {
    let mut app = McpApp::new();
    let init = app
        .handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        }))
        .unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "forma-app-mcp");

    let tools = app
        .handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "ui_status",
                "arguments": {}
            }
        }))
        .unwrap();
    let text = tools["result"]["content"][0]["text"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["controlCount"], 2);
    assert_eq!(parsed["controls"][0]["key"], "first");
    assert_eq!(parsed["controls"][1]["key"], "second");
}

#[test]
fn mcp_clicks_two_buttons_and_switches_backend_and_platform() {
    let mut app = McpApp::new();
    let click1 = app.call_tool("ui_click", &json!({"key": "first"})).unwrap();
    assert_eq!(click1["clicksAfter"], 1);
    assert_eq!(click1["action"], "actions.first");

    let click2 = app
        .call_tool("ui_click", &json!({"key": "second"}))
        .unwrap();
    assert_eq!(click2["clicksAfter"], 1);
    assert_eq!(click2["action"], "actions.second");

    let status = app
        .call_tool("ui_set_backend", &json!({"backend": "svet"}))
        .unwrap();
    assert_eq!(status["backend"], "svet");
    assert_eq!(status["totalClicks"], 2);

    let status = app
        .call_tool("ui_set_platform", &json!({"platform": "android"}))
        .unwrap();
    assert_eq!(status["platform"], "android");

    let snap = app.call_tool("ui_render_snapshot", &json!({})).unwrap();
    assert!(snap["opaqueOrTranslucentPixels"].as_u64().unwrap() > 100);
}

#[test]
fn render_snapshot_writes_valid_png_and_rejects_unsafe_paths() {
    let mut app = McpApp::new();
    let png_path = std::env::temp_dir().join(format!("forma-mcp-snap-{}.png", std::process::id()));
    let snap = app
        .call_tool(
            "ui_render_snapshot",
            &json!({
                "width": 120,
                "height": 60,
                "outputPath": png_path.to_string_lossy(),
            }),
        )
        .unwrap();
    assert_eq!(snap["width"], 120);
    assert_eq!(snap["height"], 60);
    let written = std::fs::read(&png_path).unwrap();
    std::fs::remove_file(&png_path).ok();
    assert_eq!(&written[0..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&written[12..16], b"IHDR");
    assert!(written.windows(4).any(|w| w == b"IDAT"));
    assert_eq!(&written[written.len() - 8..written.len() - 4], b"IEND");
    assert_eq!(
        snap["pngByteLength"].as_u64().unwrap(),
        written.len() as u64
    );

    for bad in [
        "../escape.png",
        "src/overwrite.png",
        ".forma/not-png.txt",
        "/etc/forbidden.png",
    ] {
        let err = app
            .call_tool("ui_render_snapshot", &json!({ "outputPath": bad }))
            .unwrap_err();
        assert!(!err.is_empty(), "expected rejection for {bad}");
    }
}

#[cfg(unix)]
#[test]
fn snapshot_refuses_linked_parent_directory() {
    let base = std::env::temp_dir().join(format!("forma-snapshot-links-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    let other = base.join("other");
    std::fs::create_dir(&other).unwrap();
    std::os::unix::fs::symlink(&other, base.join("alias")).unwrap();
    let destination = base.join("alias/new/picture.png");
    assert!(super::write_snapshot_png(destination.to_str().unwrap(), b"image").is_err());
    assert!(!other.join("new").exists());
    std::fs::remove_dir_all(base).unwrap();
}
