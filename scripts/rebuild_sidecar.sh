#!/bin/bash
# Windows Git Bash wrapper. Keep the build and atomic DLL publication in one script.
set -euo pipefail
cd "$(dirname "$0")/.."
args=(-BuildType "${1:-Release}")
if [[ "${2:-false}" == true ]]; then args+=(-Run); fi
exec pwsh.exe -NoProfile -File scripts/rebuild_sidecar.ps1 "${args[@]}"
