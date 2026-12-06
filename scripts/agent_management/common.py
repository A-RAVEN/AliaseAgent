"""Common subprocess and JSON handling for the management examples."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys


REPO = Path(__file__).resolve().parents[2]


class ManagementError(Exception):
    def __init__(self, method, detail):
        super().__init__(f"{method}: {detail}")


def parser(description):
    args = argparse.ArgumentParser(description=description)
    args.add_argument("--profile", choices=("dev", "daily", "test"), required=True)
    args.add_argument("--port", type=int)
    args.add_argument("--workspace", type=Path, required=True)
    args.add_argument("--sample", required=True, help="Path relative to the workspace")
    args.add_argument("--cli", type=Path, help="Use a precompiled management CLI")
    return args


def client(args):
    dart = Path(shutil.which("dart") or "dart")
    if sys.platform == "win32" and dart.suffix.lower() in (".bat", ".cmd"):
        # Invoke the SDK executable behind Flutter's shim so a timed-out
        # subprocess closes its own pipes when Python terminates it.
        sdk = dart.parent / "cache" / "dart-sdk" / "bin" / "dart.exe"
        if sdk.is_file():
            dart = sdk
    command = [str(args.cli.resolve())] if args.cli else [
        str(dart), "--packages=.dart_tool/package_config.json", "bin/alias_agent.dart"
    ]
    command += ["--profile", args.profile]
    if args.port is not None:
        command += ["--port", str(args.port)]

    def call(method, *, timeout=None, **params):
        try:
            result = subprocess.run(
                [*command, "call", method], cwd=REPO,
                input=json.dumps(params, ensure_ascii=False).encode("utf-8"),
                capture_output=True, check=False, timeout=timeout,
            )
        except OSError as error:
            raise ManagementError(method, error) from error
        if result.returncode:
            raise ManagementError(method, result.stderr.decode("utf-8", errors="replace").strip())
        try:
            return json.loads(result.stdout)
        except ValueError as error:
            raise ManagementError(method, "CLI did not return JSON") from error

    return call


def sample_request(args):
    workspace = args.workspace.resolve(strict=True)
    path = Path(args.sample)
    if path.is_absolute() or not (workspace / path).resolve().is_relative_to(workspace):
        raise ValueError("--sample must point inside --workspace")
    if not (workspace / path).is_file():
        raise ValueError("--sample must identify an existing file")
    return f'请用 read_file 读取工作区的 {json.dumps(path.as_posix(), ensure_ascii=False)}，引用一处原文并给出审稿结论。'


def history(call, session_id, after=None):
    messages, activities = [], {}
    params = {"anchor": "head"} if after is None else {"cursor": after}
    while True:
        page = call("message.query", sessionId=session_id, pageSize=100, **params)
        messages.extend(page["messages"])
        for activity in page.get("groupActivities", []):
            activities[activity["id"]] = activity
        cursor = page["nextCursor"]
        if cursor is None or cursor == params.get("cursor"):
            return messages, list(activities.values())
        params = {"cursor": cursor}


def emit(value):
    sys.stdout.buffer.write((json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))
