# Contributing to LemonStudioFork

**Pull requests are completely welcome!**

This project is an open-source fork of [ItsAlphaNeon/Lemon-Studio](https://github.com/ItsAlphaNeon/Lemon-Studio) (go give the upstream repo a star!). While upstream does not accept external code contributions during pre-alpha, this fork is open to community collaboration with a focus on:

- **Faithful DAW workflow reconstruction:** improving muscle-memory parity for step sequencing, piano roll editing, arranger clip manipulation, mixer routing, keyboard shortcuts, and `.flp` project compatibility.
- **GUI restructuring:** cleaner layouts, better window/panel ergonomics, sharper visual hierarchy, and smoother high-DPI behavior.
- **Stability & cross-platform polish:** bug fixes, crash isolation, audio backend reliability, and plugin hosting improvements across Windows, Linux, and macOS.

---

## How to Submit a Pull Request

1. **Fork and branch:** Fork this repository and create a descriptive branch from `main` (e.g., `fix/piano-roll-snap`, `ui/mixer-layout`, `feat/arranger-shortcut`).
2. **Develop and format:**
   - Follow the repository formatting rules in `rustfmt.toml` (`cargo fmt --all`).
   - Check for warnings (`cargo clippy --workspace`).
   - Run relevant tests (`cargo test --workspace` or crate-specific tests).
3. **Iterate faster without rebuilding plugins:**
   ```bash
   OPENSTUDIO_NO_PLUGIN_BUILD=1 cargo run -p lemonstudio --release
   ```
4. **Open a Pull Request:** Fill out the PR template clearly explaining *what* changed, *why*, and *how* you tested it (OS + audio backend). Screenshots or short clips are especially helpful for GUI changes.

See [docs/development.md](docs/development.md) for workspace structure, CLI flags (`--render`, project paths), and platform build requirements.

---

## Clean-Room & Licensing Rules

To keep the project legally clean and respectful of everyone's work:

- **GPL-3.0-or-later:** All contributions must be compatible with **GPL-3.0-or-later**. Do not introduce proprietary or GPL-incompatible dependencies.
- **Clean-room engineering only:** Never submit decompiled code, disassembled logic, or code/pseudocode derived from decompiled binaries. Interoperability features (such as `.flp` parsing or DAW behavior) must be implemented from public documentation, user-observable behavior, and written specifications.
- **Original or openly licensed assets:** Any icons, themes, fonts, or graphics you add must be your original work or come from an openly licensed source with proper attribution in `THIRD-PARTY-NOTICES.txt`.

---

## Reporting Bugs & Suggesting Ideas

- Found a bug? [Open a Bug Report](https://github.com/kiammota/LemonStudioFork/issues/new/choose) with steps to reproduce, your OS, and audio backend.
- Have a GUI or workflow improvement idea? [Open a Feature Request](https://github.com/kiammota/LemonStudioFork/issues/new/choose) or jump straight into a draft PR to discuss the approach.
