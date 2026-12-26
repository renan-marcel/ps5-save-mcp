//! `ps5-save-core` — Zero-allocation `#![no_std]` PS5 savegame/config snapshot
//! & rollback path guardrails and MCP tool catalog.
//!
//! SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(feature = "std"), no_std)]

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_PORT: u16 = 9103;

pub const MCP_INSTRUCTIONS: &str = "Native no_std Rust PS5 savegame, config & shader-cache snapshot/rollback MCP server. Use ps5_save_snapshot to capture a named copy of a directory under /data or /user/home, ps5_save_list to inspect existing snapshots, ps5_save_diff to detect added/modified/removed files since a snapshot, ps5_save_restore to roll back deterministically before each test run, and ps5_save_delete (with confirm=true) to remove an old snapshot.";

pub const MCP_TOOLS_JSON: &str = r#"[
{"name":"ps5_save_snapshot","description":"Creates a named snapshot of a save/config/cache directory under /data or /user/home into /data/ps5-save-mcp/snapshots/<name> (with metadata.txt recording source path).","annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false},"inputSchema":{"type":"object","required":["name","source_dir"],"properties":{"name":{"type":"string","description":"Snapshot name (alphanumeric, _, -)."},"source_dir":{"type":"string","description":"Absolute path under /data/ or /user/home/."}}}},
{"name":"ps5_save_restore","description":"Restores a previously captured snapshot back to its original source_dir (or an explicit target_dir under /data or /user/home). Requires confirm=true to overwrite files.","annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":true,"openWorldHint":false},"inputSchema":{"type":"object","required":["name","confirm"],"properties":{"name":{"type":"string"},"target_dir":{"type":"string"},"confirm":{"type":"boolean"}}}},
{"name":"ps5_save_list","description":"Lists all named snapshots stored in /data/ps5-save-mcp/snapshots with file count and total bytes.","annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false},"inputSchema":{"type":"object","properties":{}}},
{"name":"ps5_save_diff","description":"Compares a named snapshot against the live target directory (added, removed, modified files by size/mtime).","annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false},"inputSchema":{"type":"object","required":["name"],"properties":{"name":{"type":"string"},"target_dir":{"type":"string"}}}},
{"name":"ps5_save_delete","description":"Deletes a stored snapshot from /data/ps5-save-mcp/snapshots/<name>. Requires confirm=true.","annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":true,"openWorldHint":false},"inputSchema":{"type":"object","required":["name","confirm"],"properties":{"name":{"type":"string"},"confirm":{"type":"boolean"}}}}
]"#;

pub fn is_safe_snapshot_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn is_safe_save_dir(path: &str) -> bool {
    if path.is_empty() || path.len() > 200 || path.bytes().any(|b| b == 0 || b == b'\\') {
        return false;
    }
    if !(path.starts_with("/data/") || path.starts_with("/user/home/")) {
        return false;
    }
    if path.starts_with("/data/ps5-save-mcp") {
        return false;
    }
    for seg in path.split('/') {
        if seg == ".." || seg == "pin.txt" {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_guardrails() {
        assert!(is_safe_snapshot_name("boss_room_01"));
        assert!(!is_safe_snapshot_name("../escape"));
        assert!(is_safe_save_dir("/data/homebrew/mygame/saves"));
        assert!(is_safe_save_dir("/user/home/10000000/savedata"));
        assert!(!is_safe_save_dir("/data/ps5-save-mcp/snapshots"));
        assert!(!is_safe_save_dir("/data/foo/../pin.txt"));
        assert!(!is_safe_save_dir("/system/priv"));
    }
}
