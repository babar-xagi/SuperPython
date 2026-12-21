"""Exercise public examples and distinguish a range proof from a behavior test."""

import json
import platform
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from compiler.build import build
from compiler.frontend import analyze

ROOT = Path(__file__).resolve().parents[1]


class Examples(unittest.TestCase):
    def test_inspection_commands(self):
        for command in ("ir", "asm", "c"):
            with self.subTest(command=command):
                raw = subprocess.check_output(
                    [
                        sys.executable,
                        ROOT / "spc.py",
                        command,
                        ROOT / "examples/answer.spy",
                        "--json",
                    ]
                )
                report = json.loads(raw)
                self.assertEqual(set(report["units"]), {"double", "delta", "main"})

    def test_reject_direct_arm(self):
        with (
            tempfile.TemporaryDirectory() as tmp,
            self.assertRaisesRegex(ValueError, "select --backend opt"),
        ):
            build({}, tmp, "direct", "aarch64")

    @unittest.skipUnless(
        platform.system() == "Linux" and platform.machine() == "x86_64",
        "requires x86-64 Linux",
    )
    def test_examples_on_both_backends(self):
        fixtures = {"answer": 42, "guard": 42, "choose": 7}
        for name, expected in fixtures.items():
            text = (ROOT / "examples" / (name + ".spy")).read_text()
            for mode in ("direct", "opt"):
                with (
                    self.subTest(example=name, backend=mode),
                    tempfile.TemporaryDirectory() as tmp,
                ):
                    report = build(analyze(text), tmp, mode, "x86_64")
                    self.assertEqual(
                        subprocess.run([report["binary"]], check=False).returncode,
                        expected,
                    )

    def test_range_contract_is_weaker_than_doubling(self):
        text = (ROOT / "examples/answer.spy").read_text()
        # Returning zero still satisfies both range promises. A separate
        # execution test above checks that the real program returns 42.
        changed = text.replace("x * 2", "0")
        self.assertNotEqual(text, changed)
        analyze(changed)
