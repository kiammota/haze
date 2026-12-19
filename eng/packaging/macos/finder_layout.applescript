-- Copyright (C) 2026 ItsAlphaNeon
-- SPDX-License-Identifier: GPL-3.0-or-later
-- This file is part of Haze.

on run argv
    set volumeName to item 1 of argv
    set appName to item 2 of argv
    set productName to item 3 of argv
    tell application "Finder"
        tell disk volumeName
            open
            set current view of container window to icon view
            set toolbar visible of container window to false
            set statusbar visible of container window to false
            set bounds of container window to {200, 120, 860, 588}
            set opts to the icon view options of container window
            set arrangement of opts to not arranged
            set icon size of opts to 80
            set text size of opts to 13
            set background picture of opts to file ".background:background.tiff"
            set position of item appName of container window to {170, 190}
            set position of item "Applications" of container window to {490, 190}
            set position of item ("How to open " & productName & ".txt") of container window to {596, 54}
            close
            open
            update without registering applications
            delay 2
            close
        end tell
    end tell
end run
