"""Emit portable C for the two supported Linux targets."""

from ..frontend import Function


def c_code(name: str, f: Function) -> str:
    """Emit C11 temporaries in IR order, including arguments to nested calls."""

    def decl(target, count):
        args = ", ".join(f"int p{i}" for i in range(count)) or "void"
        return f"int sp_{target}({args})"

    lines = ['_Static_assert(sizeof(int) == 4, "requires a 32-bit int");']
    # Declare only callees referenced by this unit. Sorting keeps cache keys stable.
    calls = {(i[2], len(i) - 3) for i in f.ir if i[0] == "call"}
    lines.extend(decl(fn, length) + ";" for fn, length in sorted(calls))
    lines.append(decl(name, len(f.params)) + " {")
    for op, dst, *args in f.ir:
        if op == "label":
            lines.append(f"b{dst}: ;")
            continue
        if op == "jz":
            lines.append(f"  if (!v{dst}) goto b{args[0]};")
            continue
        if op == "ret":
            lines.append(f"  return v{dst};")
            continue
        if op == "arg":
            rhs = f"p{args[0]}"
        elif op == "const":
            rhs = str(args[0])
        elif op == "call":
            rhs = "sp_" + args[0] + "(" + ", ".join(f"v{x}" for x in args[1:]) + ")"
        else:
            rhs = f"v{args[0]} {op} v{args[1]}"
        lines.append(f"  int v{dst} = {rhs};")
    return "\n".join(lines + ["}", ""])
