"""Enforce retirement of the SDK in active source and build entry points."""
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
FORBIDDEN = re.compile(
    r"(?i)\b(?:flutter|dart)(?:\.exe|\.bat)?\s+(?:run|test|analyze|build|pub|compile)\b"
    r"|(?:\b(?:ALIASAGENT_DART|DART_SDK|FLUTTER_ROOT)\b)"
    r"|(?:['\"/\\](?:lib|bin|test|integration_test)[/\\][^\r\n'\"]*\.dart\b)"
    r"|(?:\b(?:spawn|execFile|execFileSync|spawnSync|Popen|ProcessStartInfo)\s*\(\s*['\"](?:dart|flutter)(?:\.exe|\.bat)?['\"])"
)
EXTENSIONS = {".rs", ".cs", ".csproj", ".ps1", ".py", ".bat", ".cmd", ".sh", ".mjs",
              ".toml", ".yml", ".yaml", ".cmake"}
entries = subprocess.check_output(
    ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"], cwd=ROOT
).decode("utf-8").split("\0")
bad = []
count = 0
for name in entries:
    path = ROOT / name
    if not path.is_file():
        continue  # Includes deletions not staged yet.
    if path.suffix == ".dart" or path.name in {"pubspec.yaml", "pubspec.lock", "dart_test.yaml"}:
        bad.append(name)
    if not (name.startswith(("rust/", "scripts/", "web/", "test/", "tools/", "shell/", ".github/"))
            or name in {"run.bat", "sidecar/CMakeLists.txt"}):
        continue
    if path == Path(__file__).resolve():
        continue
    if path.suffix not in EXTENSIONS and path.name not in {"package.json", "CMakeLists.txt"}:
        continue
    count += 1
    for number, line in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
        if FORBIDDEN.search(line):
            bad.append(f"{name}:{number}")
catalog = ROOT / "rust/core-host/tests/fixtures/public_methods_v1.txt"
guide = (ROOT / "Docs/user-guide/web-core-shim.md").read_text(encoding="utf-8")
for method in catalog.read_text(encoding="utf-8").splitlines():
    if not re.search(r"^\|[ \t]*`?" + re.escape(method) + r"`?[ \t]*\|", guide, re.M):
        bad.append(f"Missing RPC documentation row: {method}")
if bad:
    sys.exit("Native source check failed:\n" + "\n".join(bad))
print(f"Native source check passed ({count} active source and build files).")
