#!/bin/sh
# Installs PadCuts on any Linux. "./install.sh remove" removes it again.
set -eu
cd "$(dirname "$0")"
if [ "$(id -u)" != 0 ]; then
    command -v sudo > /dev/null || { echo "Run this as root." >&2; exit 1; }
    exec sudo sh ./install.sh "$@"
fi

to=/usr/local
case ${1-} in
    "")
        install -Dm755 padcuts "$to/bin/padcuts"
        install -Dm755 padcuts-keys "$to/lib/padcuts/padcuts-keys"
        install -Dm644 padcuts.desktop "$to/share/applications/padcuts.desktop"
        install -Dm644 icon.svg "$to/share/icons/hicolor/scalable/apps/padcuts.svg"
        install -Dm644 -t "$to/share/licenses/padcuts" LICENSE LIBRARIES.txt
        install -Dm644 70-padcuts.rules /etc/udev/rules.d/70-padcuts.rules
        if command -v restorecon > /dev/null; then restorecon -RF "$to/bin/padcuts" "$to/lib/padcuts" /etc/udev/rules.d; fi
        sh ./after-install.sh
        echo "Installed. PadCuts is in your app menu." ;;
    remove)
        sh ./before-remove.sh
        rm -rf "$to/bin/padcuts" "$to/lib/padcuts" "$to/share/applications/padcuts.desktop" \
            "$to/share/icons/hicolor/scalable/apps/padcuts.svg" "$to/share/licenses/padcuts" /etc/udev/rules.d/70-padcuts.rules
        echo "Removed. Your shortcuts are kept in ~/.config/padcuts." ;;
    *) echo "Use: ./install.sh, or: ./install.sh remove" >&2; exit 2 ;;
esac
