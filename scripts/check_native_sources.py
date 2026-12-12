"""Check native entry points, optional migration terms, and the public method table."""
import argparse
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--forbid", action="append", default=[], help="Check a retired identifier in file names and contents")
args = parser.parse_args()
terms = [s.lower().encode(encoding) for s in args.forbid for encoding in ("utf-8", "utf-16-le", "utf-16-be")]
entries = subprocess.check_output(
    ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"], cwd=ROOT
).decode("utf-8").split("\0")
bad = []
count = 0
for name in entries:
    path = ROOT / name
    if not path.is_file():
        continue
    count += 1
    if name.startswith(("windows/runner/", "macos/Runner/", "linux/runner/")):
        bad.append(name)
    if terms:
        data = path.read_bytes().lower()
        if any(term in name.lower().encode() or term in data for term in terms):
            bad.append(name)
for name, required in {
    "scripts/start_development.ps1": ["rust/core-host/Cargo.toml", "aliasagent-core.exe"],
    "scripts/aliasagent.cmd": [r"rust\core-host\target\debug\aliasagent.exe"],
    "scripts/build_windows_release.ps1": ["rust/core-host/Cargo.toml", "nativeRust = $true"],
}.items():
    content = (ROOT / name).read_text(encoding="utf-8-sig")
    if not all(marker in content for marker in required):
        bad.append(f"Native entry point missing: {name}")
catalog = ROOT / "rust/core-host/tests/fixtures/public_methods_v1.txt"
guide = (ROOT / "Docs/user-guide/web-core-shim.md").read_text(encoding="utf-8")
for method in catalog.read_text(encoding="utf-8").splitlines():
    if not re.search(r"^\|[ \t]*`?" + re.escape(method) + r"`?[ \t]*\|", guide, re.M):
        bad.append(f"Missing RPC documentation row: {method}")
if bad:
    sys.exit("Native source check failed:\n" + "\n".join(bad))
print(f"Native source check passed ({count} project files).")
