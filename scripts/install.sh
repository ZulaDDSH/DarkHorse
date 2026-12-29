#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local/bin}"
INSTALL_DESKTOP_ENTRY=1

usage() {
  cat <<'EOF'
Install DarkHorse (darkhorse CLI + darkhorse-studio desktop app).

Builds the desktop frontend and both release binaries from source. Requires
cargo, and Node.js 20.19+ or 22.12+ with npm.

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
command -v node >/dev/null 2>&1 ||
  fail "node not found. Install Node.js 20.19+ or 22.12+ from https://nodejs.org and run this script again."
command -v npm >/dev/null 2>&1 ||
  fail "npm not found. Install it with Node.js and run this script again."

node_version="$(node --version)"
if [[ ! "$node_version" =~ ^v([0-9]+)\.([0-9]+)\. ]]; then
  fail "could not read the Node.js version: $node_version"
fi
node_major="${BASH_REMATCH[1]}"
node_minor="${BASH_REMATCH[2]}"
if ! ((node_major > 22 || (node_major == 22 && node_minor >= 12) || (node_major == 20 && node_minor >= 19))); then
  fail "Node.js $node_version is too old; the frontend build needs 20.19+ or 22.12+."
fi

if [[ "$platform" == "Linux" ]]; then
  command -v cc >/dev/null 2>&1 ||
    fail "a C toolchain (cc) is required."
  command -v pkg-config >/dev/null 2>&1 ||
    fail "pkg-config is required to verify the Tauri system libraries."

  missing=""
  pkg-config --atleast-version=2.40 webkit2gtk-4.1 || missing="$missing webkit2gtk-4.1(>=2.40)"
  for package in javascriptcoregtk-4.1 libsoup-3.0 gtk+-3.0 librsvg-2.0 dbus-1; do
    pkg-config --exists "$package" || missing="$missing $package"
  done
  pkg-config --exists ayatana-appindicator3-0.1 || pkg-config --exists appindicator3-0.1 ||
    missing="$missing ayatana-appindicator3-0.1"
  if [[ -n "$missing" ]]; then
    fail "missing Tauri system libraries:$missing
Install them first, then re-run:
  Debian/Ubuntu: sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev pkg-config libdbus-1-dev
  Fedora:        sudo dnf install -y webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel libxdo-devel dbus-devel gcc gcc-c++ make pkgconf-pkg-config
  Arch:          sudo pacman -S --needed webkit2gtk-4.1 base-devel curl wget file openssl appmenu-gtk-module libayatana-appindicator librsvg xdotool dbus"
  fi
fi

echo "==> building the desktop frontend"
(
  cd crates/agent-desktop/frontend
  npm ci
  npm run build
)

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
Comment=DarkHorse desktop app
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
