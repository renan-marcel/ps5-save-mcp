# ps5-save-mcp

> **Native `#![no_std]` Rust PS5 Savegame, Config & Shader-Cache Snapshot/Rollback MCP Server (`ps5-saved.elf`, FW 1.00–14.42).**
>
> Part of the **[PS5 MCP Suite](https://renan-marcel.github.io/ps5-mcp-suite/)** · Powered by [`renan-marcel/ps5-mcp-core`](https://github.com/renan-marcel/ps5-mcp-core) + [`renan-marcel/PS5_PayloadSDK`](https://github.com/renan-marcel/PS5_PayloadSDK).

## Features

- Runs **MCP Streamable HTTP (`2025-03-26`)** directly on the PS5 at `http://<PS5_IP>:9103/mcp` + Web UI at `http://<PS5_IP>:9103/`.
- Atomic writes (`tmp + fsync + rename`), strict path guardrails (only `/data/` and `/user/home/`, `..` and `pin.txt` permanently blocked), `confirm=true` required for restore/delete.
- **5 MCP tools:** `ps5_save_snapshot`, `ps5_save_restore`, `ps5_save_list`, `ps5_save_diff`, `ps5_save_delete`.

## Build

```powershell
.\build.ps1
# Outputs out\ps5-saved.elf
```

## License

[GPL-3.0-only](LICENSE.txt)
