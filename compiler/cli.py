"""Command-line interface shared by interactive users and JSON clients."""

import argparse
import json
import subprocess
import sys
from pathlib import Path

from .backends.c11 import c_code
from .backends.x86_64 import asm
from .build import build
from .frontend import Error, analyze


def arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="SuperPython · SPython scalar compiler preview"
    )
    parser.add_argument(
        "command",
        choices=("check", "ir", "asm", "c", "build"),
        help="check a source file, inspect a lowering, or build an ELF executable",
    )
    parser.add_argument(
        "source", type=Path, metavar="FILE.spy", help="SPython source file"
    )
    parser.add_argument(
        "--backend",
        choices=("direct", "opt"),
        default="direct",
        help="build with x86-64 assembly or optimized C11",
    )
    parser.add_argument(
        "--target",
        choices=("x86_64", "aarch64"),
        default="x86_64",
        help="Linux build target (AArch64 requires opt and Zig CC)",
    )
    parser.add_argument(
        "--out-dir", type=Path, default=Path("build"), help="build root"
    )
    parser.add_argument(
        "--json", action="store_true", help="emit one JSON result on stdout"
    )
    return parser.parse_args()


def compile_source(opts: argparse.Namespace) -> dict:
    """Validate the entire file before inspecting code or touching the build cache."""
    if opts.source.suffix != ".spy":
        raise ValueError("SPython source files must use the .spy extension")
    funcs = analyze(opts.source.read_text(encoding="utf-8"))
    result = {"ok": True, "functions": list(funcs)}
    if opts.command == "build":
        result.update(build(funcs, opts.out_dir, opts.backend, opts.target))
    elif opts.command == "ir":
        result["units"] = {name: func.ir for name, func in funcs.items()}
    elif opts.command in ("asm", "c"):
        emit = asm if opts.command == "asm" else c_code
        result["units"] = {name: emit(name, func) for name, func in funcs.items()}
    return result


def main() -> int:
    opts = arguments()
    try:
        result = compile_source(opts)
    except (
        OSError,
        ValueError,
        RecursionError,
        Error,
        subprocess.CalledProcessError,
    ) as exc:
        # Tool failures and file errors have no meaningful source coordinates.
        result = {
            "ok": False,
            "source": str(opts.source),
            "line": getattr(exc, "line", None),
            "column": getattr(exc, "column", None),
            "message": str(exc),
        }

    if opts.json:
        print(json.dumps(result, sort_keys=True))
    elif not result["ok"]:
        location = str(opts.source)
        if result["line"] is not None:
            location += f":{result['line']}:{result['column']}"
        print(f"{location}: {result['message']}", file=sys.stderr)
    elif "units" in result:
        for name, unit in result["units"].items():
            print(name, unit, sep="\n")
    elif "binary" in result:
        print(f"Built {result['binary']}")
        print(
            f"Objects compiled: {len(result['compiled'])}   Reused: {result['reused']}"
        )
    else:
        print(f"Checked {opts.source} ({len(result['functions'])} functions)")
    return 0 if result["ok"] else 1
