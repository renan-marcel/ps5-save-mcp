//! `ps5-saved` — Native `#![no_std]` Rust PS5 Savegame Snapshot & Rollback MCP Server.
//! Built on `renan-marcel/ps5-mcp-core` + `renan-marcel/PS5_PayloadSDK`.
#![cfg_attr(not(test), no_std)]

use core::ffi::{c_char, c_int};
use core::fmt::Write;

use ps5_mcp_core::buf::{write_json_escaped, StackBuf};
use ps5_mcp_core::http::HttpWriter;
use ps5_mcp_core::json::{json_get_bool, json_get_str, unescape_json_str};
use ps5_mcp_core::mcp::{send_tool_text, McpServerInfo, McpToolHandler};
use ps5_mcp_runtime::{run_daemon, DaemonConfig, Ps5McpApp};
use ps5_save_core::{
    is_safe_save_dir, is_safe_snapshot_name, DEFAULT_PORT, MCP_INSTRUCTIONS, MCP_TOOLS_JSON,
    VERSION,
};

const WEB_UI_HTML: &str = include_str!("web_ui.html");

#[repr(C)]
#[derive(Clone, Copy)]
struct Ps5SnapInfo {
    name: [u8; 52],
    source: [u8; 208],
    files: u32,
    bytes: u64,
}

impl Default for Ps5SnapInfo {
    fn default() -> Self {
        Self {
            name: [0; 52],
            source: [0; 208],
            files: 0,
            bytes: 0,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Ps5SaveDiff {
    ok: i32,
    added: u32,
    removed: u32,
    modified: u32,
    unchanged: u32,
}

extern "C" {
    fn ps5_save_create_snapshot(
        name: *const c_char,
        src_dir: *const c_char,
        files_out: *mut u32,
        bytes_out: *mut u64,
    ) -> i32;
    fn ps5_save_restore_snapshot(
        name: *const c_char,
        override_target: *const c_char,
        files_out: *mut u32,
    ) -> i32;
    fn ps5_save_list_snapshots(out: *mut Ps5SnapInfo, max_out: u32) -> u32;
    fn ps5_save_diff_snapshot(name: *const c_char, override_target: *const c_char, out: *mut Ps5SaveDiff);
    fn ps5_save_delete_snapshot(name: *const c_char) -> i32;
}

fn cstr_from_bytes(raw: &[u8]) -> &str {
    let n = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    core::str::from_utf8(&raw[..n]).unwrap_or("")
}

fn to_cstr<const N: usize>(s: &str, out: &mut [u8; N]) -> bool {
    let b = s.as_bytes();
    if b.len() >= N {
        return false;
    }
    out[..b.len()].copy_from_slice(b);
    out[b.len()] = 0;
    true
}

struct SaveApp {
    fw_buf: StackBuf<64>,
}

impl SaveApp {
    const fn new() -> Self {
        Self {
            fw_buf: StackBuf::new(),
        }
    }
}

impl McpToolHandler for SaveApp {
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
        arguments_json: &str,
        id_raw: &str,
        writer: &mut W,
    ) {
        match name {
            "ps5_save_snapshot" => {
                let raw_n = json_get_str(arguments_json, "name").unwrap_or("");
                let raw_s = json_get_str(arguments_json, "source_dir").unwrap_or("");
                let mut ndec = [0u8; 64];
                let mut sdec = [0u8; 224];
                let sname = unescape_json_str(raw_n, &mut ndec);
                let sdir = unescape_json_str(raw_s, &mut sdec);
                if !is_safe_snapshot_name(sname) || !is_safe_save_dir(sdir) {
                    send_tool_text(writer, id_raw, "Invalid snapshot name or disallowed source_dir", true);
                    return;
                }
                let mut cn = [0u8; 64];
                let mut cs = [0u8; 224];
                if !to_cstr(sname, &mut cn) || !to_cstr(sdir, &mut cs) {
                    send_tool_text(writer, id_raw, "Argument too long", true);
                    return;
                }
                let mut files = 0u32;
                let mut bytes = 0u64;
                let rc = unsafe {
                    ps5_save_create_snapshot(cn.as_ptr().cast(), cs.as_ptr().cast(), &mut files, &mut bytes)
                };
                if rc != 0 {
                    send_tool_text(writer, id_raw, "Snapshot failed (check source_dir exists)", true);
                    return;
                }
                let mut out = StackBuf::<384>::new();
                let _ = write!(
                    out,
                    "{{\"ok\":true,\"name\":\"{}\",\"files_copied\":{},\"total_bytes\":{}}}",
                    sname, files, bytes
                );
                send_tool_text(writer, id_raw, out.as_str(), false);
            }
            "ps5_save_restore" => {
                let raw_n = json_get_str(arguments_json, "name").unwrap_or("");
                let confirm = json_get_bool(arguments_json, "confirm").unwrap_or(false);
                if !confirm {
                    send_tool_text(writer, id_raw, "Set confirm=true to restore snapshot", true);
                    return;
                }
                let raw_t = json_get_str(arguments_json, "target_dir").unwrap_or("");
                let mut ndec = [0u8; 64];
                let mut tdec = [0u8; 224];
                let sname = unescape_json_str(raw_n, &mut ndec);
                let tdir = unescape_json_str(raw_t, &mut tdec);
                if !is_safe_snapshot_name(sname) || (!tdir.is_empty() && !is_safe_save_dir(tdir)) {
                    send_tool_text(writer, id_raw, "Invalid snapshot name or target_dir", true);
                    return;
                }
                let mut cn = [0u8; 64];
                let mut ct = [0u8; 224];
                let _ = to_cstr(sname, &mut cn);
                let tptr = if tdir.is_empty() {
                    core::ptr::null()
                } else {
                    let _ = to_cstr(tdir, &mut ct);
                    ct.as_ptr().cast()
                };
                let mut files = 0u32;
                let rc = unsafe { ps5_save_restore_snapshot(cn.as_ptr().cast(), tptr, &mut files) };
                if rc != 0 {
                    send_tool_text(writer, id_raw, "Restore failed (snapshot not found or write error)", true);
                    return;
                }
                let mut out = StackBuf::<256>::new();
                let _ = write!(
                    out,
                    "{{\"ok\":true,\"name\":\"{}\",\"files_restored\":{}}}",
                    sname, files
                );
                send_tool_text(writer, id_raw, out.as_str(), false);
            }
            "ps5_save_list" => {
                let mut items = [Ps5SnapInfo::default(); 16];
                let n = unsafe { ps5_save_list_snapshots(items.as_mut_ptr(), 16) } as usize;
                let mut out = StackBuf::<3584>::new();
                let _ = out.write_str("{\"ok\":true,\"snapshots\":[");
                for (i, it) in items.iter().take(n).enumerate() {
                    if i > 0 {
                        let _ = out.write_str(",");
                    }
                    let _ = out.write_str("{\"name\":\"");
                    write_json_escaped(&mut out, cstr_from_bytes(&it.name));
                    let _ = out.write_str("\",\"source\":\"");
                    write_json_escaped(&mut out, cstr_from_bytes(&it.source));
                    let _ = write!(out, "\",\"files\":{},\"bytes\":{}}}", it.files, it.bytes);
                }
                let _ = out.write_str("]}");
                send_tool_text(writer, id_raw, out.as_str(), false);
            }
            "ps5_save_diff" => {
                let raw_n = json_get_str(arguments_json, "name").unwrap_or("");
                let raw_t = json_get_str(arguments_json, "target_dir").unwrap_or("");
                let mut ndec = [0u8; 64];
                let mut tdec = [0u8; 224];
                let sname = unescape_json_str(raw_n, &mut ndec);
                let tdir = unescape_json_str(raw_t, &mut tdec);
                if !is_safe_snapshot_name(sname) || (!tdir.is_empty() && !is_safe_save_dir(tdir)) {
                    send_tool_text(writer, id_raw, "Invalid snapshot name or target_dir", true);
                    return;
                }
                let mut cn = [0u8; 64];
                let mut ct = [0u8; 224];
                let _ = to_cstr(sname, &mut cn);
                let tptr = if tdir.is_empty() {
                    core::ptr::null()
                } else {
                    let _ = to_cstr(tdir, &mut ct);
                    ct.as_ptr().cast()
                };
                let mut diff = Ps5SaveDiff::default();
                unsafe { ps5_save_diff_snapshot(cn.as_ptr().cast(), tptr, &mut diff) };
                if diff.ok == 0 {
                    send_tool_text(writer, id_raw, "Diff failed (snapshot not found)", true);
                    return;
                }
                let mut out = StackBuf::<384>::new();
                let _ = write!(
                    out,
                    "{{\"ok\":true,\"name\":\"{}\",\"added\":{},\"removed\":{},\"modified\":{},\"unchanged\":{}}}",
                    sname, diff.added, diff.removed, diff.modified, diff.unchanged
                );
                send_tool_text(writer, id_raw, out.as_str(), false);
            }
            "ps5_save_delete" => {
                let raw_n = json_get_str(arguments_json, "name").unwrap_or("");
                let confirm = json_get_bool(arguments_json, "confirm").unwrap_or(false);
                if !confirm {
                    send_tool_text(writer, id_raw, "Set confirm=true to delete snapshot", true);
                    return;
                }
                let mut ndec = [0u8; 64];
                let sname = unescape_json_str(raw_n, &mut ndec);
                if !is_safe_snapshot_name(sname) {
                    send_tool_text(writer, id_raw, "Invalid snapshot name", true);
                    return;
                }
                let mut cn = [0u8; 64];
                let _ = to_cstr(sname, &mut cn);
                if unsafe { ps5_save_delete_snapshot(cn.as_ptr().cast()) } != 0 {
                    send_tool_text(writer, id_raw, "Snapshot not found", true);
                    return;
                }
                let mut out = StackBuf::<256>::new();
                let _ = write!(out, "{{\"ok\":true,\"name\":\"{}\",\"deleted\":true}}", sname);
                send_tool_text(writer, id_raw, out.as_str(), false);
            }
            _ => send_tool_text(writer, id_raw, "Unknown tool", true),
        }
    }
}

impl Ps5McpApp for SaveApp {
    fn status_json(&mut self, fw: &str, out: &mut StackBuf<512>) {
        self.fw_buf.clear();
        let _ = self.fw_buf.write_str(fw);
        let _ = out.write_str("{\"ok\":true,\"name\":\"ps5-saved\",\"version\":\"");
        let _ = out.write_str(VERSION);
        let _ = out.write_str("\",\"fw\":\"");
        write_json_escaped(out, fw);
        let _ = out.write_str("\"}");
    }

    fn web_ui_html(&self) -> Option<&'static str> {
        Some(WEB_UI_HTML)
    }
}

const CONFIG: DaemonConfig = DaemonConfig {
    app_name: "ps5-saved",
    version: VERSION,
    comm_prefix: c"ps5-saved",
    data_dir: c"/data/ps5-save-mcp",
    pin_path: c"/data/ps5-save-mcp/pin.txt",
    quiet_path: c"/data/ps5-save-mcp/quiet",
    default_port: DEFAULT_PORT,
};

#[cfg(not(test))]
#[no_mangle]
pub extern "C" fn main(
    argc: c_int,
    argv: *const *const c_char,
    _envp: *const *const c_char,
) -> c_int {
    let mut app = SaveApp::new();
    run_daemon(argc, argv, &CONFIG, &mut app)
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    extern "C" {
        fn abort() -> !;
    }
    unsafe { abort() }
}
