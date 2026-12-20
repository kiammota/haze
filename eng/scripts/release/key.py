# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check that the release public key is compatible with the updater."""

import base64
import os
import sys


def validate(value):
    lines = [line.strip() for line in value.splitlines()
             if line.strip() and not line.strip().startswith("untrusted comment:")]
    if len(lines) != 1:
        raise ValueError("Expected one minisign public key")
    try:
        decoded = base64.b64decode(lines[0], validate=True)
    except ValueError as error:
        raise ValueError("Invalid minisign public key encoding") from error
    if len(decoded) != 42 or decoded[:2] != b"Ed":
        raise ValueError("The updater requires an Ed25519 minisign public key")


def main():
    try:
        validate(os.environ.get("PUBLIC", ""))
    except ValueError as error:
        print(f"Release signing key: {error}", file=sys.stderr)
        return 1
    print("Ed25519 release public key verified")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
