# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Resolve the workspace configuration used by engineering tools."""

import os
import re
import tomllib
from pathlib import Path

from eng.scripts.common.process import ROOT


def target_directory(root: Path = ROOT, env=None) -> Path:
    env = os.environ if env is None else env
    target = Path(env.get("CARGO_TARGET_DIR") or "target")
    return target if target.is_absolute() else root / target


def workspace_version(root: Path = ROOT) -> str:
    with (root / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["workspace"]["package"]["version"]
    # Cargo requires a patch component, while Haze releases use YY.PATCH.
    internal = re.fullmatch(r"([0-9]+\.[0-9]+)\.0(-rc\.[1-9][0-9]*)?", version)
    return internal.group(1) + (internal.group(2) or "") if internal else version
