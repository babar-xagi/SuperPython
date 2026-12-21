"""Compile independent objects, then publish one statically linked Linux ELF."""

import hashlib
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from .backends.c11 import c_code
from .backends.x86_64 import asm

# A freestanding program returns through the Linux exit syscall. The shell
# exposes only the low eight bits, even though main returns a full i32.
START = {
    "x86_64": ".text\n.global _start\n_start:\ncall sp_main\nmov %eax,%edi\nmov $60,%eax\nsyscall\n",
    "aarch64": ".text\n.global _start\n_start:\nbl sp_main\nmov x8, #93\nsvc #0\n",
}


def tool(cmd):
    exe = shutil.which(cmd[0])
    if not exe:
        raise OSError("missing tool: " + cmd[0])
    return [exe] + cmd[1:]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def build(funcs, root, backend, target):
    """Cache emitted units, rechecking source and relinking on every build.

    A caller that still emits identical code can reuse its object even when
    a callee changes. Semantic checks must precede this cache lookup.
    """
    if backend not in ("direct", "opt") or target not in START:
        raise ValueError("unsupported backend or target")
    if backend == "direct" and target != "x86_64":
        raise ValueError(
            "direct supports x86_64 only, select --backend opt for aarch64"
        )
    folder = Path(root).resolve() / target / backend
    cache = folder / "objects"
    cache.mkdir(parents=True, exist_ok=True)
    if target == "aarch64":
        base = tool(["zig", "cc", "-target", "aarch64-linux-musl"])
        assembler = base + ["-c"]
        linker = base + ["-nostdlib", "-static", "-Wl,-e,_start"]
    else:
        base = tool(["gcc"]) if backend == "opt" else []
        assembler = tool(["as", "--64"])
        linker = tool(["ld", "-static", "-z", "noexecstack", "-e", "_start"])
    compiler = base + [
        "-std=c11",
        "-O2",
        "-ffreestanding",
        "-fno-stack-protector",
        "-fno-pie",
        "-fno-asynchronous-unwind-tables",
        "-c",
    ]
    outputs, rebuilt, versions = [], [], {}
    with tempfile.TemporaryDirectory(dir=folder) as td:

        def unit(name, text, ext, command):
            exe = command[0]
            if exe not in versions:
                versions[exe] = subprocess.check_output(
                    [exe, "version" if target == "aarch64" else "--version"]
                )
            # Include compiler identity and flags as well as the emitted bytes.
            key = digest(versions[exe] + repr(command).encode() + text.encode())
            obj = cache / (key + ".o")
            if not obj.is_file():
                src = Path(td) / ("unit." + ext)
                src.write_text(text)
                out = Path(td) / "unit.o"
                subprocess.run(command + [str(src), "-o", str(out)], check=True)
                os.replace(out, obj)
                rebuilt.append(name)
            outputs.append(str(obj))

        unit("_start", START[target], "s", assembler)
        for name, f in funcs.items():
            if backend == "direct":
                unit(name, asm(name, f), "s", assembler)
            else:
                unit(name, c_code(name, f), "c", compiler)
        binary = folder / "program"
        out = Path(td) / "program"
        subprocess.run(linker + outputs + ["-o", str(out)], check=True)
        # Work on the same filesystem so a failed link cannot publish a partial ELF.
        os.replace(out, binary)
    return {
        "binary": str(binary),
        "compiled": rebuilt,
        "reused": len(outputs) - len(rebuilt),
    }
