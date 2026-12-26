//! Host mock MCP server for E2E validation of `ps5-save-mcp`.
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use ps5_mcp_core::auth::{AuthGuard, AuthOutcome};
use ps5_mcp_core::http::{
    parse_content_length_header, parse_http_request_line, parse_pin_header, send_auth_failure,
    send_cors_preflight, send_pin_required, HttpMethod, HttpWriter,
};
use ps5_mcp_core::mcp::{handle_mcp_http, send_tool_text, McpServerInfo, McpToolHandler};
use ps5_save_core::{
    is_safe_save_dir, is_safe_snapshot_name, MCP_INSTRUCTIONS, MCP_TOOLS_JSON, VERSION,
};

struct MockSave;

impl McpToolHandler for MockSave {
    fn server_info(&self) -> McpServerInfo {
        McpServerInfo {
            name: "ps5-saved",
            version: VERSION,
            instructions: MCP_INSTRUCTIONS,
            tools_json: MCP_TOOLS_JSON,
        }
    }

    fn call_tool<W: HttpWriter>(
        &mut self,
        name: &str,
        _arguments_json: &str,
        id_raw: &str,
        writer: &mut W,
    ) {
        let _ = (is_safe_save_dir("/data/homebrew/saves"), is_safe_snapshot_name("snap1"));
        match name {
            "ps5_save_snapshot" => send_tool_text(
                writer,
                id_raw,
                r#"{"ok":true,"name":"snap1","files_copied":3,"total_bytes":4096}"#,
                false,
            ),
            "ps5_save_list" => send_tool_text(
                writer,
                id_raw,
                r#"{"ok":true,"snapshots":[{"name":"snap1","files":3,"bytes":4096,"source":"/data/homebrew/saves"}]}"#,
                false,
            ),
            "ps5_save_diff" => send_tool_text(
                writer,
                id_raw,
                r#"{"ok":true,"name":"snap1","added":0,"removed":0,"modified":1,"unchanged":2}"#,
                false,
            ),
            "ps5_save_restore" => send_tool_text(
                writer,
                id_raw,
                r#"{"ok":true,"name":"snap1","files_restored":3}"#,
                false,
            ),
            "ps5_save_delete" => send_tool_text(
                writer,
                id_raw,
                r#"{"ok":true,"name":"snap1","deleted":true}"#,
                false,
            ),
            _ => send_tool_text(writer, id_raw, "Unknown tool", true),
        }
    }
}

fn main() {
    let pin = env::args().nth(1).unwrap_or_else(|| "910300".into());
    let mut arr = [0u8; 6];
    arr.copy_from_slice(&pin.as_bytes()[..6]);
    let mut guard = AuthGuard::new(arr);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    println!("READY {port}");
    let _ = std::io::stdout().flush();
    let start = Instant::now();
    let mut handler = MockSave;

    for stream in listener.incoming().flatten() {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let Ok(mut writer) = stream.try_clone() else { continue };
        let mut reader = BufReader::new(stream);
        let mut first = String::new();
        if reader.read_line(&mut first).unwrap_or(0) == 0 {
            continue;
        }
        let Some(req) = parse_http_request_line(&first) else { continue };
        let mut pin_hdr = String::new();
        let mut cl = 0usize;
        loop {
            let mut h = String::new();
            let n = reader.read_line(&mut h).unwrap_or(0);
            if n == 0 || h == "\r\n" || h == "\n" {
                break;
            }
            if let Some(p) = parse_pin_header(&h) {
                pin_hdr = p.to_string();
            } else if let Some(c) = parse_content_length_header(&h) {
                cl = c;
            }
        }
        let mut body = vec![0u8; cl];
        if cl > 0 && reader.read_exact(&mut body).is_err() {
            continue;
        }
        if req.method == HttpMethod::Options {
            send_cors_preflight(&mut writer);
        } else if req.path == "/mcp" {
            if req.method == HttpMethod::Get || req.method == HttpMethod::Delete {
                handle_mcp_http(req.method, "", &mut handler, &mut writer);
                continue;
            }
            if pin_hdr.is_empty() {
                send_pin_required(&mut writer);
                continue;
            }
            match guard.verify(pin_hdr.as_bytes(), start.elapsed().as_millis() as u64) {
                AuthOutcome::Accepted => {
                    handle_mcp_http(req.method, &String::from_utf8_lossy(&body), &mut handler, &mut writer);
                }
                other => send_auth_failure(&mut writer, other),
            }
        }
    }
}
