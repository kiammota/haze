# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check the native modules in the plugin bundles required by the test suite."""

import platform

from eng.scripts.package.plugins import bundle_layout, module_path, plugin_config


def required_modules(directory, *, system=None, machine=None, plugins=None):
    system = system or platform.system()
    arch, suffix, _, _ = bundle_layout(system, machine or platform.machine())
    plugins = plugin_config()["plugins"] if plugins is None else plugins
    return [module_path(directory / f"{plugin['name']}.{format}", plugin["name"], system, arch, suffix)
            for plugin in plugins for format in ("clap", "vst3")]


def missing_modules(directory):
    return [path for path in required_modules(directory) if not path.is_file() or path.stat().st_size == 0]
