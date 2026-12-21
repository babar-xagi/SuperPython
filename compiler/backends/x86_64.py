"""Emit one System V x86-64 assembly unit per checked function."""

from ..frontend import Function

REGS = ("edi", "esi", "edx", "ecx", "r8d", "r9d")
ALU = {"+": "add", "-": "sub", "*": "imul"}
CC = {"==": "e", "!=": "ne", "<": "l", "<=": "le", ">": "g", ">=": "ge"}


def mem(i):
    return f"DWORD PTR [rbp - {4 * (i + 1)}]"


def asm(name: str, f: Function) -> str:
    """Keep every scalar in a 4-byte slot across calls.

    The frame pointer push restores System V stack alignment on entry.
    Round the local frame up to preserve it at each nested call.
    """
    size = (4 * f.slots + 15) & ~15
    lines = [
        ".intel_syntax noprefix",
        ".text",
        f".global sp_{name}",
        f"sp_{name}:",
        "push rbp",
        "mov rbp, rsp",
        f"sub rsp, {size}",
    ]
    for op, dst, *args in f.ir:
        if op == "label":
            lines.append(f".Lb{dst}:")
        elif op == "jz":
            lines.extend([f"cmp {mem(dst)}, 0", f"je .Lb{args[0]}"])
        elif op == "ret":
            lines.extend([f"mov eax, {mem(dst)}", "leave", "ret"])
        elif op == "arg":
            lines.append(f"mov {mem(dst)}, {REGS[args[0]]}")
        elif op == "const":
            lines.append(f"mov {mem(dst)}, {args[0]}")
        else:
            if op == "call":
                for reg, slot in zip(REGS, args[1:]):
                    lines.append(f"mov {reg}, {mem(slot)}")
                lines.append(f"call sp_{args[0]}")
            else:
                a, b = args
                lines.append(f"mov eax, {mem(a)}")
                if op in ALU:
                    lines.append(f"{ALU[op]} eax, {mem(b)}")
                else:
                    # SETcc writes only AL. Clear the high bits before saving a bool.
                    lines.extend(
                        [f"cmp eax, {mem(b)}", f"set{CC[op]} al", "movzx eax, al"]
                    )
            lines.append(f"mov {mem(dst)}, eax")
    return "\n".join(lines) + "\n"
