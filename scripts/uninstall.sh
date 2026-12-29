#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local/bin}"
REMOVE_DESKTOP_ENTRY=1

usage() {
  cat <<'EOF'
Remove the DarkHorse CLI and native desktop binaries.

Usage: scripts/uninstall.sh [--prefix <dir>] [--keep-desktop-entry]

Options:
  --prefix <dir>        Install directory (default: ${PREFIX:-$HOME/.local/bin})
  --keep-desktop-entry  Leave the Linux application-menu launcher in place
  -h, --help            Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --prefix)
      [[ $# -ge 2 ]] || { echo "error: --prefix requires a directory" >&2; exit 2; }
      PREFIX="$2"
      shift 2
      ;;
    --prefix=*)
      PREFIX="${1#*=}"
      shift
      ;;
    --keep-desktop-entry)
      REMOVE_DESKTOP_ENTRY=0
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

[[ -n "$PREFIX" ]] || { echo "error: install prefix is empty" >&2; exit 2; }
case "$PREFIX" in
  /*) ;;
  *) PREFIX="$(pwd)/$PREFIX" ;;
esac
PREFIX="${PREFIX%/}"

exe_suffix=""
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) exe_suffix=".exe" ;;
esac

removed=0
for binary in "darkhorse$exe_suffix" "darkhorse-studio$exe_suffix"; do
  if [[ -f "$PREFIX/$binary" ]]; then
    rm -f "$PREFIX/$binary"
    echo "    removed $PREFIX/$binary"
    removed=$((removed + 1))
  fi
done

if [[ "$(uname -s)" == "Linux" && "$REMOVE_DESKTOP_ENTRY" -eq 1 ]]; then
  desktop_file="${XDG_DATA_HOME:-$HOME/.local/share}/applications/darkhorse.desktop"
  if [[ -f "$desktop_file" ]]; then
    rm -f "$desktop_file"
    echo "    removed $desktop_file"
    removed=$((removed + 1))
  fi
fi

if [[ "$removed" -eq 0 ]]; then
  echo "==> nothing to remove in $PREFIX"
else
  echo "==> DarkHorse uninstalled from $PREFIX"
fi
