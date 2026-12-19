#!/usr/bin/env bash
# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

# Packs a release build of Haze as an AppImage (the release workflow's Linux download):
#
#   scripts/release/appimage.sh <haze program> <version> <out.AppImage> [nightly]
#
# The AppDir holds the program, its desktop entry (crates/ui/app/assets/haze.desktop, with the version added)
# and its icon. A nightly's is named and looks its own (haze-nightly, as the program's app id says), so that it
# sits beside Haze on a desktop. No libraries go in: the program links only the C and C++ runtimes and ALSA, which every desktop
# distribution has, and loads X11, Wayland and JACK itself when they are there. It is built on an older Ubuntu than CI
# uses so that those runtimes are old enough for the distributions in use.
#
# Needs appimagetool: on the PATH, or named by APPIMAGETOOL (the workflow downloads it). The AppImage runtime it adds
# is the static one, which needs no FUSE library on the user's system.
set -euo pipefail

if [ $# -lt 3 ] || [ $# -gt 4 ]; then
    echo "usage: $0 <haze program> <version> <out.AppImage> [nightly]" >&2
    exit 2
fi
bin=$1
version=$2
out=$3
if [ "${4:-}" = nightly ]; then
    id=haze-nightly
    name="Haze Nightly"
else
    id=haze
    name="Haze"
fi
root=$(cd "$(dirname "$0")/../.." && pwd)
assets=$root/crates/ui/app/assets
desktop_icon=$assets/haze-desktop.png

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
appdir=$work/Haze.AppDir
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps"

install -m755 "$bin" "$appdir/usr/bin/haze"
install -m644 "$desktop_icon" "$appdir/usr/share/icons/hicolor/256x256/apps/$id.png"
install -m644 "$desktop_icon" "$appdir/$id.png"
ln -s "$id.png" "$appdir/.DirIcon"
sed -e "/^\[Desktop Entry\]/a X-AppImage-Version=$version" -e "s/^Name=.*/Name=$name/" -e "s/^Icon=.*/Icon=$id/" \
    -e "s/^StartupWMClass=.*/StartupWMClass=$id/" "$assets/haze.desktop" >"$appdir/$id.desktop"
cp "$appdir/$id.desktop" "$appdir/usr/share/applications/$id.desktop"

# The AppImage runtime sets APPIMAGE to the AppImage's own path, which is what Haze's updater replaces.
cat >"$appdir/AppRun" <<'APPRUN'
#!/bin/sh
here="$(dirname "$(readlink -f "$0")")"
exec "$here/usr/bin/haze" "$@"
APPRUN
chmod 755 "$appdir/AppRun"

ARCH=$(uname -m) "${APPIMAGETOOL:-appimagetool}" --no-appstream "$appdir" "$out"
echo "$out"
