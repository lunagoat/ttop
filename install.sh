#!/usr/bin/env bash
set -euo pipefail

REPO_URL="https://github.com/lunagoat/ttop.git"
PREFIX="${TTOP_PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"

bold()  { printf '\033[1m%s\033[0m\n' "$*"; }
info()  { printf '\033[1;36m==>\033[0m \033[1m%s\033[0m\n' "$*"; }
ok()    { printf '\033[1;32m✓\033[0m %s\n' "$*"; }
warn()  { printf '\033[1;33m!\033[0m %s\n' "$*"; }
error() { printf '\033[1;31m✖\033[0m %s\n' "$*" >&2; exit 1; }

if [[ "$(uname -s)" != "Linux" ]]; then
    error "ttop currently targets Linux (/proc and /sys)."
fi

if ! command -v cargo >/dev/null 2>&1; then
    warn "Rust toolchain (cargo) is required to build ttop."
    echo "  On CachyOS / Arch:  sudo pacman -S rust"
    echo "  Or via rustup:      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    exit 1
fi

mkdir -p "$BIN_DIR"

# If executed from inside an existing ttop checkout, build directly from it.
if [[ -f "./Cargo.toml" ]] && grep -q '^name = "ttop"' ./Cargo.toml 2>/dev/null; then
    info "Building and installing ttop from local checkout..."
    cargo install --path . --root "$PREFIX" --force
else
    if ! command -v git >/dev/null 2>&1; then
        error "git is required to clone ttop. Install it with: sudo pacman -S git"
    fi
    TMP_DIR="$(mktemp -d)"
    trap 'rm -rf "$TMP_DIR"' EXIT

    info "Cloning $REPO_URL..."
    git clone --depth 1 "$REPO_URL" "$TMP_DIR/ttop"

    info "Building and installing ttop to $BIN_DIR/ttop..."
    cargo install --path "$TMP_DIR/ttop" --root "$PREFIX" --force
fi

ok "Installed ttop to $BIN_DIR/ttop"

case ":$PATH:" in
    *":$BIN_DIR:"*)
        ok "Run 'ttop' to get started!"
        ;;
    *)
        warn "$BIN_DIR is not in your PATH."
        echo "  Add this to your shell config (~/.bashrc, ~/.zshrc, or config.fish):"
        echo "    export PATH=\"$BIN_DIR:\$PATH\""
        ;;
esac
