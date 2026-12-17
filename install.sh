#!/bin/sh
# itefix installer for Linux
#   curl -fsSL https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.sh | sudo sh
set -eu
REPO="TeaFaris/ite-upgrade-mode-fix"
URL="https://github.com/$REPO/releases/latest/download/itefix-linux-x86_64"

if [ "$(id -u)" -ne 0 ]; then
    echo "run it with sudo: curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | sudo sh"
    exit 1
fi
if [ "$(uname -m)" != x86_64 ]; then
    echo "itefix is built for x86_64 only (every ASUS ROG laptop is), this machine is $(uname -m)"
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if ! curl -fsSL "$URL" -o "$tmp/itefix" || ! curl -fsSL "$URL.sha256" -o "$tmp/itefix.sha256"; then
    echo "could not download $URL"
    echo "check the internet connection. if it keeps failing, open an issue: https://github.com/$REPO/issues"
    exit 1
fi
want=$(cut -d' ' -f1 "$tmp/itefix.sha256")
have=$(sha256sum "$tmp/itefix" | cut -d' ' -f1)
if [ "$want" != "$have" ]; then
    echo "the download is damaged (sha256 $have, expected $want). nothing was installed, try again"
    exit 1
fi
install -m 755 "$tmp/itefix" /usr/local/bin/itefix
echo "installed /usr/local/bin/itefix"
echo
itefix status || true
