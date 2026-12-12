#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local/bin}"
INSTALL_DESKTOP_ENTRY=1

usage() {
  cat <<'EOF'
Install DarkHorse (darkhorse CLI + native darkhorse-studio window).

Usage: scripts/install.sh [--prefix <dir>] [--no-desktop-entry]

Options:
  --prefix <dir>       Install directory (default: ${PREFIX:-$HOME/.local/bin})
  --no-desktop-entry   Do not write the Linux application-menu launcher
  -h, --help           Show this help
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
    --no-desktop-entry)
      INSTALL_DESKTOP_ENTRY=0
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

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

fail() {
  echo "error: $*" >&2
  exit 1
}

platform="$(uname -s)"
exe_suffix=""
case "$platform" in
  MINGW* | MSYS* | CYGWIN*) exe_suffix=".exe" ;;
esac

command -v cargo >/dev/null 2>&1 ||
  fail "cargo not found. Install Rust from https://rustup.rs and run this script again."

if [[ "$platform" == "Linux" ]]; then
  command -v cc >/dev/null 2>&1 ||
    fail "a C toolchain (cc) is required to build the windowing stack."
  command -v pkg-config >/dev/null 2>&1 ||
    fail "pkg-config is required to verify the windowing libraries."

  missing=""
  for package in x11 xkbcommon wayland-client gl; do
    pkg-config --exists "$package" || missing="$missing $package"
  done
  if [[ -n "$missing" ]]; then
    fail "missing Linux windowing libraries:$missing
Install them first, then re-run:
  Debian/Ubuntu: sudo apt-get install -y build-essential pkg-config libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev
  Fedora:        sudo dnf install -y gcc pkgconf-pkg-config libX11-devel libxkbcommon-devel wayland-devel mesa-libGL-devel
  Arch:          sudo pacman -S --needed base-devel pkgconf libx11 libxkbcommon wayland mesa"
  fi
fi

echo "==> building release binaries (agent-cli, agent-desktop)"
cargo build --release -p agent-cli -p agent-desktop

install_binary() {
  local source="$1" target_name="$2"
  [[ -f "$source" ]] || fail "expected release binary not found: $source"
  mkdir -p "$PREFIX"
  install -m 0755 "$source" "$PREFIX/$target_name"
  echo "    installed $PREFIX/$target_name"
}

install_binary "target/release/darkhorse$exe_suffix" "darkhorse$exe_suffix"
install_binary "target/release/darkhorse-desktop$exe_suffix" "darkhorse-studio$exe_suffix"

if [[ "$platform" == "Linux" && "$INSTALL_DESKTOP_ENTRY" -eq 1 ]]; then
  applications_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
  mkdir -p "$applications_dir"
  desktop_file="$applications_dir/darkhorse.desktop"
  cat >"$desktop_file" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=DarkHorse
GenericName=Agent Runtime Studio
Comment=Native client for the DarkHorse agent-harness
Exec=$PREFIX/darkhorse-studio
Icon=utilities-terminal
Terminal=false
Categories=Development;IDE;
EOF
  chmod 0644 "$desktop_file"
  echo "    installed $desktop_file"
fi

echo "==> DarkHorse installed"
echo "    darkhorse        $PREFIX/darkhorse$exe_suffix"
echo "    darkhorse-studio $PREFIX/darkhorse-studio$exe_suffix"
case ":$PATH:" in
  *":$PREFIX:"*) ;;
  *) echo "    note: add $PREFIX to PATH to launch by name" ;;
esac
