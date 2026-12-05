#!/bin/bash
# ============================================================================
# AliasAgent Clean Rebuild Script
# Rebuilds C++ sidecar DLL via Flutter CMake's sidecar_build target,
# then publishes the development DLL and its dependencies.
# ============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

# -- configuration -----------------------------------------------------------
BUILD_TYPE="${1:-Debug}"           # Debug | Release | Profile
RUN_AFTER="${2:-false}"            # true to flutter run after build

SIDECAR_SRC="$PROJECT_ROOT/sidecar"
SIDECAR_BUILD="$SIDECAR_SRC/build/windows"
FLUTTER_BUILD_DIR="$PROJECT_ROOT/build/windows/x64"

# -- colors ------------------------------------------------------------------
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

step()  { echo -e "${GREEN}[*]${NC} $1"; }
warn()  { echo -e "${YELLOW}[!]${NC} $1"; }
error() { echo -e "${RED}[X]${NC} $1"; exit 1; }

# ============================================================================
step "=== Clean Building AliasAgent Sidecar ($BUILD_TYPE) ==="

# ---------------------------------------------------------------------------
# 1. Clean previous build artifacts (prevents generator mismatch)
# ---------------------------------------------------------------------------
step "Cleaning previous build..."
rm -rf "$SIDECAR_BUILD"
step "Clean complete."

# ---------------------------------------------------------------------------
# 2. Ensure Flutter CMake build directory is configured
# ---------------------------------------------------------------------------
if [ ! -f "$FLUTTER_BUILD_DIR/CMakeCache.txt" ]; then
  error "Flutter CMake build dir not configured: $FLUTTER_BUILD_DIR
  Run 'flutter build windows --debug' first to generate the CMake cache,
  or 'flutter run -d windows' to let Flutter configure it automatically."
fi

# ---------------------------------------------------------------------------
# 3. Build sidecar via Flutter CMake target
# ---------------------------------------------------------------------------
step "Building sidecar via Flutter CMake (sidecar_build target)..."
cmake --build "$FLUTTER_BUILD_DIR" --config "$BUILD_TYPE" --target sidecar_build

# Verify output
DLL_PATH="$SIDECAR_BUILD/$BUILD_TYPE/sidecar.dll"
if [ ! -f "$DLL_PATH" ]; then
  error "Build failed: $DLL_PATH not found"
fi
step "Build succeeded: $DLL_PATH"

# ---------------------------------------------------------------------------
# 4. Publish the same development DLL generation as the other launchers
# ---------------------------------------------------------------------------
step "Publishing development DLL..."
cd "$PROJECT_ROOT"
powershell.exe -NoProfile -File scripts/sync_sidecar_dll.ps1 -SourceDirectory "sidecar/build/windows/$BUILD_TYPE"

# ---------------------------------------------------------------------------
# 6. Optional: Flutter run
# ---------------------------------------------------------------------------
if [ "$RUN_AFTER" = "true" ]; then
  step "Starting Flutter app..."
  ALIASAGENT_PROFILE=dev flutter run -d windows
fi

# ---------------------------------------------------------------------------
step "=== Done! ==="
echo ""
echo "  Sidecar DLL: $DLL_PATH"
echo ""
echo "  Next: ALIASAGENT_PROFILE=dev flutter run -d windows"
