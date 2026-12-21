"""Compare the independent Rust and Python CLIs on the shared P0 syntax."""

import json
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PYTHON = [sys.executable, str(ROOT / "spc.py")]
RUST = (
    [str(Path(sys.argv[1]).resolve())]
    if len(sys.argv) > 1
    else [str(ROOT / "target/release/spy")]
)


def report(driver, source, mode, *flags):
    proc = subprocess.run(
        [*driver, mode, str(source), "--json", *flags],
        check=False,
        capture_output=True,
        text=True,
    )
    data = json.loads(proc.stdout)
    if proc.returncode != (0 if data["ok"] else 1):
        raise RuntimeError((driver, data, proc.stderr))
    return data


def main():
    answer = (ROOT / "examples/answer.spy").read_text()
    positive = [
        (ROOT / f"examples/{name}.spy").read_text()
        for name in ("answer", "guard", "choose")
    ]
    positive += [
        f"def main() -> i32:\n    return {expr}"
        for expr in (
            "1 + 2 * 3",
            "-2147483648",
            "0x7fff_ffff",
            "1 - 2 - 3",
            "(-3) * (-4)",
        )
    ]
    positive += [
        f"def main() -> i32:\n    if -3 {op} 3:\n        return 1\n    else:\n        return 0"
        for op in ("<", "<=", ">", ">=", "==", "!=")
    ]
    negative = [(ROOT / "examples/overflow.spy").read_text()]
    negative += [
        answer.replace(old, new)
        for old, new in [
            ("double(21)", "double(101)"),
            ("result <= 200", "result <= 199"),
            ("x >= 0", "x >= 101"),
            ("value: i32", "value: bool"),
        ]
    ]
    negative += [
        f"def main() -> i32:\n    return {expr}"
        for expr in (
            "True",
            "True + 1",
            "2147483648",
            "-2147483648 - 1",
            "65536 * 65536",
            "main()",
            "missing",
        )
    ]
    with tempfile.TemporaryDirectory() as td:
        path = Path(td) / "test.spy"
        for text in positive:
            path.write_text(text)
            for mode in ("check", "ir", "asm", "c"):
                ref = report(PYTHON, path, mode)
                other = report(RUST, path, mode)
                if not ref["ok"] or ref != other:
                    raise AssertionError((text, mode, ref, other))
        for text in negative:
            path.write_text(text)
            ref = report(PYTHON, path, "check")
            other = report(RUST, path, "check")
            if ref["ok"] or ref != other:
                raise AssertionError((text, ref, other))
        if platform.system() == "Linux" and shutil.which("zig"):
            arm = report(
                RUST,
                ROOT / "examples/answer.spy",
                "build",
                "--target",
                "aarch64",
                "--backend",
                "opt",
                "--out-dir",
                td,
            )
            header = Path(arm["binary"]).read_bytes()[:20]
            if header[:6] != b"\x7fELF\x02\x01" or header[18:20] != b"\xb7\x00":
                raise AssertionError("Expected little-endian AArch64 ELF")
            print("AArch64 ELF header verified")
    print(
        f"Parity passed for {len(positive)} valid and {len(negative)} rejected programs"
    )


if __name__ == "__main__":
    main()
