#!/bin/bash
# Windows Git Bash wrapper. Keep the build and atomic DLL publication in one script.
set -euo pipefail
cd "$(dirname "$0")/.."
args=(-BuildType "${1:-Release}")
if [[ "${2:-false}" == true ]]; then args+=(-Run); fi
PS_EXE="$(command -v pwsh.exe || command -v powershell.exe)"
exec "$PS_EXE" -NoProfile -ExecutionPolicy Bypass -File scripts/rebuild_sidecar.ps1 "${args[@]}"
