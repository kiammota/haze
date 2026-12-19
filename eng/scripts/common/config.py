# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Resolve the workspace configuration used by engineering tools."""

import os
import tomllib
from pathlib import Path

from eng.scripts.common.process import ROOT


def target_directory(root: Path = ROOT, env=None) -> Path:
    env = os.environ if env is None else env
    target = Path(env.get("CARGO_TARGET_DIR") or "target")
    return target if target.is_absolute() else root / target


def workspace_version(root: Path = ROOT) -> str:
    with (root / "Cargo.toml").open("rb") as manifest:
        return tomllib.load(manifest)["workspace"]["package"]["version"]
