#!/bin/sh
# Optional, one-time: makes this TetherLock folder show up with its icon in
# your app menu and taskbar. Safe to run again after moving the folder.
# Nothing is installed system-wide; it only writes your own user folders.
set -e
here="$(cd "$(dirname "$0")" && pwd)"
apps="$HOME/.local/share/applications"
mkdir -p "$apps"
sed -e "s|^Exec=.*|Exec=$here/TetherLock|" -e "s|^Icon=.*|Icon=$here/tetherlock.png|" "$here/TetherLock.desktop" > "$apps/tetherlock.desktop"
chmod +x "$apps/tetherlock.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$apps" || true
echo "Done. TetherLock should now show its icon in the app menu (you may need to log out and back in, or restart the taskbar)."
