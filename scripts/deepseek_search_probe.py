"""Inspect DeepSeek discovery with a fresh, isolated sidecar per invocation.

Default discovery uses synthetic credentials. Only --search reads an actual
configuration and issues a paid query. Never print keys or raw request bodies.
"""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import sys
import tempfile


def sidecar_path():
    native = Path(__file__).resolve().parents[1] / "build" / "dev-native"
    digest = (native / "current.txt").read_text(encoding="ascii").strip()
    if not re.fullmatch(r"[0-9a-f]{64}", digest):
        raise ValueError("Invalid development sidecar pointer")
    return native / digest / "sidecar.dll"


def search_config(options):
    if options.search is None:
        config = {"session_model": {
            "base_url": options.session_base,
            "api_key": options.session_key,
        }}
        if not options.no_deepseek_section:
            config["deepseek"] = {"base_url": options.own_base}
            if not options.no_own_key:
                config["deepseek"]["api_key"] = options.own_key
        return config

    # Keep the live endpoint and key together. Simulation flags apply only
    # to discovery, never to a real provider credential.
    path = Path(os.environ.get("ALIASAGENT_CONFIG") or Path.home() / ".aliasagent/config.json")
    settings = json.loads(path.read_text(encoding="utf-8-sig"))
    config = dict(settings.get("search") or {})
    config.pop("session_model", None)
    name = settings.get("agent_types", {}).get("general", {}).get("provider")
    provider = settings.get("providers", {}).get(name, {})
    if not provider.get("kind") and isinstance(provider.get("api_key"), str):
        config["session_model"] = {
            "base_url": provider.get("base_url") or "https://api.anthropic.com",
            "api_key": provider["api_key"],
        }
    return config


def call(lib, name, *args):
    function = getattr(lib, name)
    function.argtypes = [ctypes.c_char_p] * len(args)
    function.restype = ctypes.c_char_p
    result = function(*(arg.encode("utf-8") for arg in args))
    if result is None:
        raise RuntimeError(f"Empty sidecar response for {name}")
    return result.decode("utf-8")


def probe(options):
    lib = ctypes.CDLL(str(sidecar_path()))
    config = search_config(options)
    if not json.loads(call(lib, "ensure_search_infra", json.dumps(config)))["ok"]:
        raise RuntimeError("Could not initialize search")
    names = [item["name"] for item in json.loads(call(lib, "get_search_providers"))]
    print("[探针] 后端名", names)
    if "deepseek" not in names:
        print("[探针] 结论：DeepSeek 搜索不可用。请核对 api.deepseek.com 地址和 search.deepseek 配置。")
        return int(options.search is not None)
    print("[探针] 结论：DeepSeek 搜索可用。")
    if options.search is None:
        return 0
    request = {"query": options.search, "max_results": options.max_results, "providers": ["deepseek"]}
    with tempfile.TemporaryDirectory(prefix="aliasagent-search-") as workspace:
        handle = json.loads(call(lib, "create_context", "search-probe"))["handle"]
        try:
            if call(lib, "set_workspace", handle, workspace):
                raise RuntimeError("Could not set the temporary workspace")
            response = json.loads(call(lib, "web_search", handle, json.dumps(request)))
        finally:
            call(lib, "dispose_context", handle)
    entry = response.get("results", {}).get("deepseek")
    if not entry or entry.get("error"):
        raise RuntimeError("DeepSeek search failed")
    for item in entry.get("results", []):
        print(item.get("title"), item.get("url"))
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--no-deepseek-section", action="store_true")
    parser.add_argument("--no-own-key", action="store_true")
    parser.add_argument("--own-key", default="synthetic-provider-key")
    parser.add_argument("--own-base", default="")
    parser.add_argument("--session-key", default="synthetic-session-key")
    parser.add_argument("--session-base", default="https://api.deepseek.com/anthropic")
    parser.add_argument("--search", help="Send one paid query using the configured provider")
    parser.add_argument("--max-results", type=int, default=5)
    try:
        sys.exit(probe(parser.parse_args()))
    except (OSError, ValueError, KeyError, RuntimeError) as error:
        print(f"Probe failed: {error}", file=sys.stderr)
        sys.exit(2)
