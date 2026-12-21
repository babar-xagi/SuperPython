import json
import platform
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from compiler.build import build
from compiler.frontend import Error, analyze

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = (ROOT / "examples/answer.spy").read_text()
START = "def main() -> i32:\n    return "


class Analysis(unittest.TestCase):
    def test_abstract_ranges(self):
        self.assertEqual(analyze(EXAMPLE)["double"].result.hi, 200)
        analyze(START + "-2147483648")
        analyze(START + "2147483647")
        analyze(START + "(-4) * (-5)")

    def test_invalid(self):
        for source, reason in [
            (START + "True", "return requires"),
            (START + "True + 1", "arithmetic expects"),
            (START + "2147483648", "outside i32"),
            (START + "-2147483648 - 1", "overflow"),
            (START + "65536 * 65536", "overflow"),
            (START + "0 / 1", "unsupported"),
            (START + "main()", "recursive"),
            (START + "missing", "unknown local"),
            (START + "1\n" + START + "2", "duplicate"),
            ("import os\n" + START + "0", "only function"),
            (EXAMPLE.replace("double(21)", "double(101)"), "double.x requires"),
            (EXAMPLE.replace("double(21)", "double(-1)"), "double.x requires"),
            (EXAMPLE.replace("result <= 200", "result <= 199"), "return requires"),
            (EXAMPLE.replace("x >= 0", "x >= 101"), "contradictory"),
            (EXAMPLE.replace("value: i32", "value: bool"), "incorrect local"),
            (EXAMPLE.replace("if x < 0:", "if x:"), "condition must"),
            (EXAMPLE.replace("x - 1", "x + 1"), "overflow"),
            (
                EXAMPLE.replace("return delta", "value: i32 = 5\n    return delta"),
                "immutable",
            ),
        ]:
            with self.subTest(source=source), self.assertRaisesRegex(Error, reason):
                analyze(source)

    def test_source_extension(self):
        with tempfile.TemporaryDirectory() as tmp:
            for suffix, code in [(".spy", 0), (".txt", 1), ("", 1)]:
                source = Path(tmp) / ("answer" + suffix)
                source.write_text(EXAMPLE)
                proc = subprocess.run(
                    [
                        sys.executable,
                        str(ROOT / "spc.py"),
                        "check",
                        str(source),
                        "--json",
                    ],
                    check=False,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(proc.returncode, code)
                report = json.loads(proc.stdout)
                self.assertEqual(report["ok"], code == 0)
                if code:
                    self.assertIn(".spy", report["message"])

    def test_cli_diagnostic(self):
        proc = subprocess.run(
            [
                sys.executable,
                str(ROOT / "spc.py"),
                "check",
                str(ROOT / "examples/overflow.spy"),
                "--json",
            ],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(proc.returncode, 1)
        msg = json.loads(proc.stdout)
        self.assertFalse(msg["ok"])
        self.assertEqual(msg["line"], 3)
        self.assertIn("overflow", msg["message"])


@unittest.skipUnless(
    platform.system() == "Linux" and platform.machine() == "x86_64",
    "native tests require x86-64 Linux",
)
class Native(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.out = d.name

    def run_example(self, source, mode, expected):
        report = build(analyze(source), self.out, mode, "x86_64")
        status = subprocess.run([report["binary"]], check=False).returncode
        self.assertEqual(status, expected)
        return report

    def test_cache_and_edit(self):
        for mode in ["direct", "opt"]:
            with self.subTest(mode=mode):
                first = self.run_example(EXAMPLE, mode, 42)
                self.assertEqual(first["reused"], 0)
                self.assertEqual(self.run_example(EXAMPLE, mode, 42)["compiled"], [])
                changed = EXAMPLE.replace("x * 2", "x * 1")
                self.assertEqual(
                    self.run_example(changed, mode, 21)["compiled"], ["double"]
                )

    def test_calls_and_signed_comparisons(self):
        source = """def choose(ok: bool, a: i32, b: i32, c: i32, d: i32, e: i32) -> i32:
    if ok:
        if a < b:
            return e
        else:
            return d
    else:
        return c

def main() -> i32:
    return choose(-1 <= 0, -2147483648, 2, 33, 44, 55)
"""
        for mode in ["direct", "opt"]:
            self.run_example(source, mode, 55)
            self.run_example(source.replace("-1 <= 0", "0 != 0"), mode, 33)
            self.run_example(source.replace("a < b", "a >= b"), mode, 44)
            self.run_example(START + "-1", mode, 255)

    @unittest.skipUnless(shutil.which("zig"), "Zig required to cross compile")
    def test_aarch64_elf(self):
        report = build(analyze(EXAMPLE), self.out, "opt", "aarch64")
        header = Path(report["binary"]).read_bytes()[:20]
        self.assertEqual(header[:6], b"\x7fELF\x02\x01")
        self.assertEqual(int.from_bytes(header[18:20], "little"), 183)


if __name__ == "__main__":
    unittest.main()
