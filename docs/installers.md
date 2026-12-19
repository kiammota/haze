# Installers

## Overview

How Haze is installed on each platform, where it goes, and how installing fits with the updater. The release
workflow and the updater are in [releasing.md](releasing.md). The decisions here were made on 2026-11-29.

## Installation and update behavior

**An installer runs once. Every update after that is the updater replacing the program file in place.**

The program has a fixed path with no version in it, and every shortcut, menu entry and pin points at that path. An
update swaps the file at that path and touches nothing else. So a shortcut is made once, by the first install, and
nothing ever deletes or remakes it except uninstalling. That keeps pins on the taskbar, the Start menu, the Dock and
Linux launchers from being lost.

| Platform | First install | Updates |
|---|---|---|
| Windows | `Haze.msi` | The updater replaces `Haze.exe` |
| Linux | `Haze.AppImage` | The updater replaces the AppImage |
| macOS | `Haze.dmg`, dragged to Applications | The updater replaces `Haze.app` (from the release's zip) |

A nightly is a separate program with its own name everywhere: `HazeNightly.msi`,
`HazeNightly.AppImage`, `HazeNightly.dmg`, installed beside Haze rather than over it. The two can
be installed at the same time: each has its own folder, shortcuts, taskbar identity, install record and update
downloads, and installing, updating or uninstalling one never touches the other's. The only thing they share is the
plugins for other DAWs (below).

Nothing is signed by a paid certificate on any platform (decided 2026-11-29). Windows shows SmartScreen's warning, and
macOS needs Open Anyway once. Updates the program installs itself don't ask again on either platform: the updater
downloads them itself, so they carry no downloaded-from-the-internet mark.

## Installation paths

| | Program | Shortcuts and menu entries | Update downloads |
|---|---|---|---|
| Windows | `%LOCALAPPDATA%\Programs\Haze\Haze.exe` | `Haze.lnk` in the Start menu (no folder), and on the desktop if chosen | `%LOCALAPPDATA%\Haze\Updates\<channel>` |
| Windows, nightly | `%LOCALAPPDATA%\Programs\Haze Nightly\HazeNightly.exe` | `Haze Nightly.lnk` | as above |
| macOS | `/Applications/Haze.app`, or wherever the user put it | The Dock | `~/Library/Caches/Haze/Updates/<channel>` |
| Linux | `~/Applications/Haze.AppImage`, or wherever the user put it | `~/.local/share/applications/haze.desktop` | `~/.cache/Haze/Updates/<channel>` |

Settings, presets and the rest of the user folder stay where [paths](../crates/shared/paths/src/lib.rs) puts them.
Installing and uninstalling never touch them.

The plugins for other DAWs, when chosen, go to the per-user plugin folders that every DAW scans:

| | VST3 | CLAP |
|---|---|---|
| Windows | `%LOCALAPPDATA%\Programs\Common\VST3` | `%LOCALAPPDATA%\Programs\Common\CLAP` |
| macOS | `~/Library/Audio/Plug-Ins/VST3` | `~/Library/Audio/Plug-Ins/CLAP` |
| Linux | `~/.vst3` | `~/.clap` |

These are the folders `python -m eng.scripts.package.plugins --install` uses, so a build from source and an installed copy
agree on where the plugins are.

### Stable installation paths

1. **No version in any path or file name** a shortcut or the updater uses. Major versions are not installed side by
   side; an update replaces the one copy.
2. **The program is installed into a folder of its own**, though it is one file today, so files can be added beside it
   later without moving it.
3. **Where it was installed is recorded**, and nothing assumes the default. Windows:
   `HKEY_CURRENT_USER\Software\Haze\Install\<Stable|Nightly>`, with `Path` (the folder), `Installer` (`msi`,
   or `exe` when the setup `.exe` ran it), `Layout` (1, the layout described here), and what was chosen:
   `StartShortcut`, `DesktopShortcut` and `Plugins` (1 each when it was made or installed). Where the plugins went is in
   `HKEY_CURRENT_USER\Software\Haze\Install\Plugins` (`VST3` and `CLAP`, the folders), shared by both
   channels. A later version that has to change the layout reads `Layout` and moves what it must, but never the program
   itself, whose path the shortcuts hold.
4. **Installs are per user.** No admin rights are asked for, by the installer or by an update, because the program's
   folder belongs to the user. Installing for all users (Program Files) is not offered: an update would then need
   admin rights. If it is ever added, such a copy leaves updating to whoever installed it.
5. **Each Windows channel has fixed identities**, used by every version and never changed:

   | | Stable | Nightly |
   |---|---|---|
   | MSI upgrade code | `{1E9F662A-4A65-471D-A243-3FC43C6EFC29}` | `{B37EF146-B0E5-4266-A040-028173A742D0}` |
   | Setup `.exe` (bundle) upgrade code | `{C84F2340-EA3B-43D2-B7D3-8A86CC5C4A0C}` | `{2E4337A8-4755-406E-B644-58F9643D3A61}` |
   | Program component | `{C5AADEFF-E231-4D3E-A9E2-B55A71B1464E}` | `{44068DC2-9981-4502-A64E-83FC6D56D1F0}` |
   | Install record component | `{45717EBC-EEA2-4522-A673-470FB499D70C}` | `{88F97A45-6B9E-48DF-A2DD-D9030BADDAFA}` |
   | Start menu shortcut component | `{6A57A2BE-D051-4916-AFB6-DF7DC1B939FA}` | `{4087233F-A4BF-4211-ADB7-9B59CB1ABAC0}` |
   | Desktop shortcut component | `{95FB165E-97DE-4C70-92F9-8DFE15DBE1FE}` | `{992ED4D7-31CE-498F-AFA5-85D8B314781E}` |
   | Plugins record component | `{AE8980C5-63FD-432B-A8B6-77CB26CAE1DD}` | `{816E19F3-B57C-4BAF-960A-2D4377D9F8F8}` |
   | Taskbar identity (AppUserModelID) | `Haze.Haze` | `Haze.HazeNightly` |

   Shared by both: the plugin folders' record component, `{8A9CC1C5-FB3B-4CBE-B611-ED179163E89A}`, and the plugins'
   own components, whose identities WiX makes from their paths.

## Windows

The installer is `Haze.msi`, built with WiX ([eng/packaging/windows](../eng/packaging/windows)). Every rule about
files, shortcuts and upgrades is written there. (A setup `.exe` that ran the `.msi` behind a window of its own was tried
and dropped: the `.msi` is enough.)

A first install asks two things, both ticked to start with:

- **Install the VST3 and CLAP plugins for other DAWs.** Haze has its plugins built in; these are for other
  DAWs.
- **Add a shortcut to the desktop.**

The Start menu shortcut is always made. On the command line they are `INSTALLPLUGINS` and `DESKTOPSHORTCUT` for the
`.msi` (`1` or `0`), `InstallPlugins` and `DesktopShortcut` for the setup `.exe`.

An install over an installed copy (an update by hand, or the other installer) doesn't ask: it reads what was chosen
from the install record and keeps it. A plugin or desktop shortcut that was left out stays out. (Windows Installer on
its own would fall back to the defaults here, and so install the plugins the user had declined.)

### Plugin installation and ownership

An installed plugin belongs to the `.msi` that installed it, and uninstalling removes it. So the installer is careful
about which plugins it takes on:

- **Lemon plugins in the plugin folder already**, put there by something other than an installer (a `.zip`, or
  `eng.scripts.package.plugins --install` from a build): the plugins box starts unticked, with a note that ticking it replaces those
  and removes them with Haze. Left unticked, the installer doesn't touch them. It tells by looking for one of
  the release's CLAP plugins in the default CLAP folder, with no plugin record (below) saying an installer put it there.
- **Plugins installed by the other channel**: the box starts ticked, and the two share them. Windows Installer counts
  the products using each plugin, so they stay until the last of the two is uninstalled.
- **Where they go** is recorded once, in `Install\Plugins`, by whichever installed them first. Every later run reads it
  back, so a second channel, an update and an uninstall all use the same folders, even when the first install was told
  other folders (`VST3FOLDER` and `CLAPFOLDER` on the `.msi`'s command line) and the later one wasn't.

### User-deleted shortcuts

- The shortcuts are made by the first install only. Each is a plain shortcut to the program's path (never an
  "advertised" MSI shortcut, which points at the MSI rather than the program), carrying the channel's AppUserModelID.
  Haze sets the same ID on itself when it starts, so the taskbar treats its window, the shortcut and a pin as
  one program, and a nightly and Haze as two.
- Each shortcut's component has a fixed identity, the same in every version, with a registry value under
  `HKEY_CURRENT_USER\Software\Haze\Install\<channel>` as its key, and is marked never to be overwritten. A
  later `.msi` run over an installed copy finds the value there and leaves the shortcut alone: not rewritten, and not
  made again if the user deleted it.
- A newer `.msi` removes the older one only after it has installed itself (`MajorUpgrade` scheduled after
  `InstallExecute`), so there is no moment when the shortcut's component belongs to nobody and is deleted. Deleting a
  shortcut is what unpins it.
- Only uninstalling removes the shortcuts.
- Updates never run an installer at all.

### Installer versions

An MSI version is `major.minor.build`, with major and minor at most 255 and build at most 65535, so a nightly's dated
version can't be used as it is. The `.msi` and the setup `.exe` carry:

- a tagged release: its version, `0.1.0`
- a nightly: `YY.MONTH.DAY×100+N`, so `2026.11.29.1` is `26.11.2901` (N at most 99)

Both only go up. Stable and nightly versions are never compared: the channels have different upgrade codes. The
program itself keeps its real version, which is what Haze, the updater and the release show.

After an update the program is newer than the `.msi` that installed it. That's fine: Windows Installer never replaces a
program with an older one, so repairing or rerunning an older `.msi` keeps the newer program, and a `.msi` older than
the installed one refuses to install.

### Uninstallation

It removes the program, the shortcuts, the plugins it installed (from the recorded folders), the install record, and
what the updater leaves next to the program (`Haze.exe.old`, `.Haze.exe.new`). The user folder is kept. The plugins are shared by
Haze and its nightly when both installed them: they stay until the last of the two is uninstalled.

### Installer appearance

The installers are in Pith, the look of Haze's plugin editors and its website: a dark ground (`#2b2b2b`), grey
outlined cards, lemon (`#ffe066`) for what is on, Barlow and Cuprum type.

A nightly's are set apart at a glance, so nobody takes one for a normal install:

- Their windows are the night sky of the Nightly logo: its gradient, its moon and craters, and its stars, with night
  blue cards and blue-grey quieter text, which reads better on it than Pith's greys.
- "Haze Nightly" is written with Nightly in lemon.
- The first page opens with "A nightly build: the newest changes, and the least tested." in lemon.
- The program in Add and Remove Programs and the `.dmg`'s volume have the moon icon.

Windows Installer draws the `.msi`'s dialogs, so only part of them can be ours. The background art, the text's colour
and the layout are ours; the buttons and check boxes are Windows' own. Text other than the art is Segoe UI, as Windows
Installer can only use fonts Windows has.

The art is drawn by [installer_art.py](../eng/scripts/assets/installer_art.py) from the product's fonts and colours, and committed,
so a build needs no tools to make it.

### Building Windows installers

[msi.py](../eng/scripts/package/msi.py) builds the `.msi` from the program, the plugins and a version. It needs
WiX 6.0.2 (a .NET tool) with its Util extension. Install it with `dotnet tool install --global wix --version 6.0.2`
and `wix extension add -g WixToolset.Util.wixext/6.0.2`. WiX is pinned to
6.0.2 because WiX 7 makes everyone building with it accept its maintainers' licence first.

Things about Windows Installer's and WiX's windows that cost time to find, so they aren't found again:

- **`.msi` dialogs**: a control drawn over the full-window background picture is hidden unless the picture is in the
  tab order (`TabSkip="no"`). Text in the grey `#ececec` (236) comes out black, so the text is white and `#e0e0e0`.
  Windows Installer's own progress text (`ActionText`) ignores the text's style and comes out black, so it isn't used.
  `REMOVE` isn't set yet when the last page shows after uninstalling, so the Remove button sets a property of its own.
  A check box is ticked when its property has any value, `0` included, so `0` is made blank before the window shows.
- **Testing on a machine with Lemon plugins installed**: give the `.msi` scratch folders (`VST3FOLDER=...
  CLAPFOLDER=...`) on the first install. Every later run, uninstalling included, then uses them, and the real plugin
  folders are never touched. Testing without them once took over a developer's installed plugins and then removed
  them, which is what the rules above now prevent.

## macOS

`Haze.dmg` opens a Finder window in Pith: `Haze.app` on the left, Applications on the right, an arrow
between them, and under them the steps to open it the first time:

1. Drag Haze to Applications.
2. Open it. macOS says it can't check it: choose Done.
3. Open **System Settings ▸ Privacy & Security** and choose **Open Anyway** next to Haze.

The window also has `How to open Haze.txt`, which has the same steps and the Terminal command that does the same
(`xattr -dr com.apple.quarantine "/Applications/Haze.app"`), to copy. Right-clicking and choosing Open no longer
gets past this on macOS 15 and later.

The `.dmg` is made by [eng/scripts/package/dmg.py](../eng/scripts/package/dmg.py) with `hdiutil` and Finder's own window settings,
so it needs nothing installed beyond macOS. The plugins are not in the `.dmg`: macOS installs work by dragging, and
copying plugins into the plugin folders is a second step; Haze offers it at first start instead (below).

The updater keeps downloading the release's zip, not the `.dmg`: the `.dmg` is only for the first install.

Not yet tried on a Mac (the script was written on Windows); the first nightly's `.dmg` is where to check it:

- **Finder draws the icons' names itself**, in its own colour: black in light mode, white in dark. No setting changes
  that, so on the dark background the names may be hard to read in light mode. If they are, the wells under the icons
  get a lighter strip where the names sit.
- **Finder lays the window out** on the build machine (AppleScript). Where it can't, the script still makes the `.dmg`,
  with Finder's plain window, and warns; a release whose macOS build log shows that warning has a plain window.

Ad hoc signing gives every build a different signature. macOS remembers permissions such as the microphone by
signature, so it may ask for the microphone again after each update. Signing with a certificate of the project's own
(free, still not notarized) would give every build the same identity; that is to be tried on a Mac before alpha.

## Linux

Haze is only an AppImage. It updates itself already (`$APPIMAGE` is what the updater replaces). On first start
it offers, once:

- **to add itself to the applications menu**: it moves the AppImage to `~/Applications` (keeping its name) and writes
  its desktop entry and icon to `~/.local/share`. It doesn't offer when the AppImage is already in `~/Applications`, or
  when AppImageLauncher or Gear Lever look after it.
- **to install the VST3 and CLAP plugins for other DAWs** into `~/.vst3` and `~/.clap`.

Updates replace the file at the same path, so the desktop entry, and any pin to it, never changes.

## Updater behavior for installed builds

Done already: the updater checks the signed manifest, downloads this platform's file, checks its size and SHA-256,
replaces the program in place and starts it again ([releasing.md](releasing.md)).

To do, before the first nightly goes out, because copies already out there keep the updater they were built with:

- [ ] **A format number in the manifest.** An updater that meets a newer format says to download the update by hand
  instead of misreading it.
- [ ] **More than one release key.** Every copy trusts the keys built into it. With a second, offline key built in, a
  lost or leaked key can be replaced without stranding every installed copy.
- [ ] **Downloads in the local cache folders** above, not in the roaming `%APPDATA%` (Windows) or `~/.config`.
- [ ] **The Windows taskbar identity** (the AppUserModelID above) set by the program at start.
- [ ] **Add/Remove Programs shows the updated version.** After an update on Windows, the updater sets `DisplayVersion`
  on the install's uninstall entry: the `.msi`'s, or the setup `.exe`'s when that is what installed it, found by their
  upgrade codes.
- [ ] **The plugins are updated with the program.** When the install record (Windows), or a note in the user folder
  (macOS, Linux), says the plugins were installed, the update replaces them too, from the release's plugin zip, which
  the manifest then lists with its size and SHA-256.

To do with the installers:

- [ ] Linux: the first-start offers above.
- [ ] macOS: offer to move `Haze.app` to Applications when it is opened from the `.dmg` or from Downloads,
  rather than only saying it can't update itself from there; and the plugins offer.

## Download website

The download page offers, per platform, the installer: `Haze.msi`, the
`.dmg`, the AppImage. While the newest release is a nightly and there is no alpha yet, the nightly is the one offered.
Until a release has installers it falls back to that release's program files (`Haze.exe`, the zip). The site
finds the files by these names, so renaming one means changing the site's `scripts/fetch-github-data.mjs` too.

## Verifying installers

On Windows, with the stable and the nightly `.msi` both:

1. Install. Pin the program to Start and to the taskbar.
2. Install a newer `.msi` (or the setup `.exe`) of the same channel over it. The pins are still there, and the
   shortcut's file is the one from step 1 (its creation time hasn't changed).
3. Delete the desktop shortcut and install a newer one again: the shortcut doesn't come back.
4. Uninstall: the program, the shortcuts and the plugins are gone; the user folder is not.
5. Install both channels with plugins, uninstall one: the plugins are still there.
6. Install without the desktop shortcut and without plugins, then install a newer one over it: neither appears.
7. With Lemon plugins copied into the plugin folder by hand, install: the plugins box starts unticked, with its note.
   Leave it unticked, install, update and uninstall: the hand-copied plugins are unchanged.

Steps 2 to 7 were checked on 2026-11-29, with the plugins going to scratch folders. Pins themselves weren't: step 2
checks the shortcut file stays the same one, which is what keeps them.
