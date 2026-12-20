# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import base64
import unittest

from eng.scripts.release.key import validate


class ReleaseKeyTests(unittest.TestCase):
    def test_accepts_ed25519_key_or_public_key_file(self):
        key = base64.b64encode(b"Ed" + bytes(40)).decode()
        validate(key)
        validate("untrusted comment: minisign public key\n" + key + "\n")

    def test_rejects_invalid_and_other_algorithms(self):
        for value in ("", "not a key", "RWQ=", base64.b64encode(b"SD" + bytes(64)).decode(), "a\nb"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                validate(value)


if __name__ == "__main__":
    unittest.main()
