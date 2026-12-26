"""E2E test validating ps5-save-mcp against the official MCP Python SDK."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from pathlib import Path

import httpx
import pytest
from mcp import ClientSession
from mcp.client.streamable_http import streamable_http_client

REPO_ROOT = Path(__file__).resolve().parents[1]


def _find_cargo() -> str:
    found = shutil.which("cargo")
    if found:
        return found
    return str(Path.home() / ".cargo" / "bin" / ("cargo.exe" if os.name == "nt" else "cargo"))


@pytest.mark.asyncio
async def test_ps5_save_mcp_e2e() -> None:
    cargo = _find_cargo()
    build = subprocess.run(
        [cargo, "build", "--example", "mock_save_mcp", "-p", "ps5-save-core"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert build.returncode == 0, build.stderr

    bin_name = "mock_save_mcp.exe" if os.name == "nt" else "mock_save_mcp"
    exe = REPO_ROOT / "target" / "debug" / "examples" / bin_name
    proc = subprocess.Popen([str(exe), "910300"], cwd=REPO_ROOT, stdout=subprocess.PIPE, text=True)
    try:
        assert proc.stdout is not None
        ready = proc.stdout.readline().strip()
        port = int(ready.split()[1])
        url = f"http://127.0.0.1:{port}/mcp"

        async with httpx.AsyncClient(headers={"Authorization": "Bearer 910300"}) as hc:
            async with streamable_http_client(url, http_client=hc) as (r, w):
                async with ClientSession(r, w) as s:
                    init = await s.initialize()
                    assert init.server_info.name == "ps5-saved"
                    tools = await s.list_tools()
                    assert len(tools.tools) == 5

                    snap = json.loads(
                        (
                            await s.call_tool(
                                "ps5_save_snapshot",
                                {"name": "snap1", "source_dir": "/data/homebrew/saves"},
                            )
                        ).content[0].text
                    )
                    assert snap["ok"] is True

                    lst = json.loads((await s.call_tool("ps5_save_list", {})).content[0].text)
                    assert lst["snapshots"][0]["name"] == "snap1"

                    diff = json.loads(
                        (await s.call_tool("ps5_save_diff", {"name": "snap1"})).content[0].text
                    )
                    assert diff["modified"] == 1

                    res = json.loads(
                        (
                            await s.call_tool(
                                "ps5_save_restore", {"name": "snap1", "confirm": True}
                            )
                        ).content[0].text
                    )
                    assert res["files_restored"] == 3

                    dl = json.loads(
                        (
                            await s.call_tool(
                                "ps5_save_delete", {"name": "snap1", "confirm": True}
                            )
                        ).content[0].text
                    )
                    assert dl["deleted"] is True
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
