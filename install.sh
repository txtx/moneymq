#!/bin/bash

set -euo pipefail

###############################################
#                 PLATFORM DETECT             #
###############################################

OS="$(uname)"
case "$OS" in
  Darwin)  ON_MACOS=1 ;;
  Linux)   ON_LINUX=1 ;;
  *) echo "moneymq is only supported on macOS and Linux." >&2; exit 1 ;;
esac

PRODUCT="moneymq"
BASE_URL="https://github.com/txtx/moneymq/releases/latest/download"

# CPU architecture → correct tarball
if [[ -n "${ON_MACOS-}" ]]; then
  ARCH="$(uname -m)"
  if [[ "$ARCH" == "arm64" ]]; then
    TAR_URL="${BASE_URL}/${PRODUCT}-darwin-arm64.tar.gz"
  else
    TAR_URL="${BASE_URL}/${PRODUCT}-darwin-x64.tar.gz"
  fi
else
  TAR_URL="${BASE_URL}/${PRODUCT}-linux-x64.tar.gz"
fi

###############################################
#              INSTALL LOCATION               #
###############################################

# Prefer ~/.local/bin if it exists or can be created
if mkdir -p "$HOME/.local/bin" 2>/dev/null; then
  INSTALL_DIR="$HOME/.local/bin"
else
  # fallback
  mkdir -p "$HOME/bin"
  INSTALL_DIR="$HOME/bin"
fi

DST="${INSTALL_DIR}/${PRODUCT}"

###############################################
#                   COLORS                    #
###############################################

if [[ -t 1 ]]; then
  tty_escape() { printf "\033[%sm" "$1"; }
else
  tty_escape() { :; }
fi

tty_mkbold() { tty_escape "1;$1"; }

tty_blue="$(tty_mkbold 34)"
tty_green="$(tty_mkbold 32)"
tty_orange="$(tty_mkbold 33)"
tty_bold="$(tty_mkbold 39)"
tty_reset="$(tty_escape 0)"

###############################################
#                 UTILITIES                   #
###############################################

shell_join() {
  local arg; printf "%s" "$1"; shift
  for arg in "$@"; do printf " %s" "${arg// /\ }"; done
}

abort() {
  printf "%s\n" "$@" >&2
  exit 1
}

ohai() {
  printf "${tty_orange}→${tty_bold} %s${tty_reset}\n" "$(shell_join "$@")"
}

###############################################
#                  CLEANUP                    #
###############################################

CLEAN_FILES=(
  "${PRODUCT}.tar.gz"
  "${PRODUCT}.tar"
  "${PRODUCT}"
)

cleanup() {
  for f in "${CLEAN_FILES[@]}"; do
    [[ -f "$f" ]] && rm -f "$f"
  done
}

trap cleanup EXIT

###############################################
#               DOWNLOAD + EXTRACT            #
###############################################

echo ""
ohai "Downloading and installing ${tty_green}${PRODUCT}${tty_reset} from ${tty_orange}${TAR_URL}${tty_reset}"

curl -s -o "${PRODUCT}.tar.gz" -L "$TAR_URL"
gzip -d "${PRODUCT}.tar.gz"
tar -xf "${PRODUCT}.tar"

# macOS quarantine attribute
if [[ -n "${ON_MACOS-}" ]]; then
  xattr -d com.apple.quarantine "./${PRODUCT}" 2>/dev/null || true
fi

###############################################
#                 INSTALL                     #
###############################################

ohai "Installing ${DST}"

# User-land install (no sudo)
install -m 0755 "${PRODUCT}" "${DST}"

echo -e "${tty_green}✓${tty_reset} Install successful"

###############################################
#               PATH CHECK                    #
###############################################

if ! command -v "${PRODUCT}" >/dev/null 2>&1; then
  echo ""
  echo "⚠️  ${PRODUCT} is not in your PATH."
  echo "   Add this to your shell config (e.g. ~/.zshrc or ~/.bashrc):"
  echo "     export PATH=\"${INSTALL_DIR}:\$PATH\""
  echo ""
fi

###############################################
#                 EPILOG                      #
###############################################

cat <<EOS
${tty_green}
  ███╗   ███╗ ██████╗ ███╗   ██╗███████╗██╗   ██╗███╗   ███╗ ██████╗
  ████╗ ████║██╔═══██╗████╗  ██║██╔════╝╚██╗ ██╔╝████╗ ████║██╔═══██╗
  ██╔████╔██║██║   ██║██╔██╗ ██║█████╗   ╚████╔╝ ██╔████╔██║██║   ██║
  ██║╚██╔╝██║██║   ██║██║╚██╗██║██╔══╝    ╚██╔╝  ██║╚██╔╝██║██║▄▄ ██║
  ██║ ╚═╝ ██║╚██████╔╝██║ ╚████║███████╗   ██║   ██║ ╚═╝ ██║╚██████╔╝
  ╚═╝     ╚═╝ ╚═════╝ ╚═╝  ╚═══╝╚══════╝   ╚═╝   ╚═╝     ╚═╝ ╚══▀▀═╝
${tty_reset}
${tty_orange}→${tty_reset} Run ${tty_green}${PRODUCT} --help${tty_reset} to get started
${tty_orange}→${tty_reset} Documentation: ${tty_orange}https://docs.money.mq${tty_reset}
EOS
