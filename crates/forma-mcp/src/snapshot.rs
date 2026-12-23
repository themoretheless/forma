//! `preview_snapshot` answers from the Studio page with a PNG data URL: the HTML preview is a live
//! DOM, so the frame is rasterized there. This module turns that reply into something a caller can
//! keep next to the project — the MCP server writes the file, because the browser cannot — and keeps
//! the base64 payload out of the tool result when a path was asked for.
use serde_json::Value;
use std::path::Path;

/// Writes the snapshot to `outputPath` when the caller named one, reporting its byte size either way.
pub fn finish(mut result: Value, args: &Value) -> Result<Value, String> {
    let data_url = result
        .get("dataUrl")
        .and_then(Value::as_str)
        .ok_or("preview_snapshot: the Studio reply has no image")?
        .to_owned();
    let base64 = data_url
        .split_once(',')
        .map(|(_, payload)| payload)
        .ok_or("preview_snapshot: the Studio reply is not a data URL")?;
    let bytes = decode_base64(base64).map_err(|error| format!("preview_snapshot: {error}"))?;
    let object = result
        .as_object_mut()
        .ok_or("preview_snapshot: the Studio reply is not an object")?;
    object.insert("bytes".into(), Value::from(bytes.len()));
    let Some(output) = args.get("outputPath").and_then(Value::as_str) else {
        return Ok(result);
    };
    let path = Path::new(output);
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("preview_snapshot: {}: {error}", parent.display()))?;
    }
    std::fs::write(path, &bytes).map_err(|error| format!("preview_snapshot: {output}: {error}"))?;
    object.remove("dataUrl");
    object.insert("path".into(), Value::from(output));
    Ok(result)
}

fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for (index, byte) in text.bytes().enumerate() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err(format!("invalid base64 character at byte {index}")),
        } as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data_url(bytes: &[u8]) -> String {
        // The MCP server has no base64 dependency for encoding; the test builds the small payloads
        // it checks from a fixed alphabet table instead.
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::from("data:image/png;base64,");
        for chunk in bytes.chunks(3) {
            let mut buffer = 0u32;
            for (index, byte) in chunk.iter().enumerate() {
                buffer |= u32::from(*byte) << (16 - index * 8);
            }
            for index in 0..4 {
                if index < chunk.len() + 1 {
                    let position = (buffer >> (18 - index * 6)) & 63;
                    out.push(char::from(ALPHABET[position as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    #[test]
    fn decodes_a_png_payload_from_the_data_url() {
        let png = [0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
        let result = finish(json!({ "dataUrl": data_url(&png), "width": 2 }), &json!({}));
        let result = result.unwrap();
        assert_eq!(result["bytes"], 8);
        assert!(
            result["dataUrl"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
    }

    #[test]
    fn writes_the_file_and_reports_its_path_instead_of_the_payload() {
        let directory = std::env::temp_dir().join("forma-mcp-preview-snapshot");
        let _ = std::fs::remove_dir_all(&directory);
        let png = [0x89u8, 0x50, 0x4e, 0x47];
        let path = directory.join("nested").join("shot.png");
        let args = json!({ "outputPath": path.to_string_lossy() });
        let result = finish(json!({ "dataUrl": data_url(&png) }), &args).unwrap();
        assert!(result.get("dataUrl").is_none());
        assert_eq!(result["path"], serde_json::json!(path.to_string_lossy()));
        assert_eq!(std::fs::read(&path).unwrap(), png);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn rejects_a_reply_without_an_image() {
        assert!(finish(json!({}), &json!({})).is_err());
        assert!(finish(json!({ "dataUrl": "not-a-data-url" }), &json!({})).is_err());
    }
}
