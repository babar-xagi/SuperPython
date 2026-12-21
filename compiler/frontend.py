"""SPython 0.1. Parse inert syntax, check ranges, lower to basic blocks."""

import ast
from dataclasses import dataclass, field

from .ranges import HIGH, LOW, TYPES, Type, arithmetic_range, restrict

OPS = {ast.Add: "+", ast.Sub: "-", ast.Mult: "*"}
CMP = {
    ast.Lt: "<",
    ast.LtE: "<=",
    ast.Gt: ">",
    ast.GtE: ">=",
    ast.Eq: "==",
    ast.NotEq: "!=",
}
INVERT = {"<": ">=", "<=": ">", ">": "<=", ">=": "<", "==": "!=", "!=": "=="}


class Error(Exception):
    """Keep source coordinates one-based for both the CLI and JSON output."""

    def __init__(self, node, message):
        self.line = getattr(node, "lineno", 1)
        self.column = getattr(node, "col_offset", 0) + 1
        super().__init__(message)


def need(ok, node, message):
    if not ok:
        raise Error(node, message)


def annotation(node):
    need(
        isinstance(node, ast.Name) and node.id in TYPES,
        node,
        "expected i32 or bool annotation",
    )
    return TYPES[node.id]


def literal(n):
    # bool subclasses int in Python. SPython keeps these types disjoint.
    # Fold the sign first so the valid minimum -2147483648 is accepted.
    if isinstance(n, ast.Constant) and type(n.value) is int:
        return n.value
    if (
        isinstance(n, ast.UnaryOp)
        and isinstance(n.op, ast.USub)
        and isinstance(n.operand, ast.Constant)
        and type(n.operand.value) is int
    ):
        return -n.operand.value
    return None


def bound(n):
    if (
        isinstance(n, ast.Compare)
        and len(n.ops) == 1
        and isinstance(n.left, ast.Name)
        and type(n.ops[0]) in CMP
    ):
        x = literal(n.comparators[0])
        if x is not None and LOW <= x <= HIGH:
            return n.left.id, CMP[type(n.ops[0])], x
    return None


@dataclass
class Function:
    node: ast.FunctionDef
    params: dict[str, Type]
    result: Type
    body: list[ast.stmt]
    ir: list[tuple] = field(default_factory=list)
    slots: int = 0


RESERVED = {"result", "requires", "ensures", "i32", "bool"}


def valid_name(name, node):
    need(
        name.isascii() and name not in RESERVED,
        node,
        f"reserved or unsupported name: {name}",
    )


def signature(n):
    """Collect caller obligations and return guarantees before checking bodies."""
    need(
        isinstance(n, ast.FunctionDef),
        n,
        "only function definitions allowed at module level",
    )
    valid_name(n.name, n)
    a = n.args
    need(
        not (
            n.decorator_list
            or getattr(n, "type_params", [])
            or a.posonlyargs
            or a.defaults
            or a.kwonlyargs
            or a.vararg
            or a.kwarg
        )
        and len(a.args) <= 6,
        n,
        "use a plain function with up to six typed parameters",
    )
    params = {}
    for p in a.args:
        valid_name(p.arg, p)
        need(p.arg not in params, p, "duplicate parameter")
        params[p.arg] = annotation(p.annotation)
    result = annotation(n.returns)
    body = list(n.body)
    while body and isinstance(body[0], ast.Expr):
        c = body.pop(0).value
        need(
            isinstance(c, ast.Call)
            and isinstance(c.func, ast.Name)
            and c.func.id in ("requires", "ensures")
            and len(c.args) == 1
            and not c.keywords,
            c,
            "expected requires(condition) or ensures(condition)",
        )
        rule = bound(c.args[0])
        need(rule, c, "contract must compare an i32 name with an i32 literal")
        name, op, x = rule
        need(op != "!=", c, "use a contiguous range for a contract")
        post = c.func.id == "ensures"
        need(
            name == "result" if post else name in params,
            c,
            "use a parameter in requires and result in ensures",
        )
        t = result if post else params[name]
        need(t.kind == "i32", c, "range contracts require i32")
        t = restrict(t, op, x)
        need(t.lo <= t.hi, c, "contradictory contract")
        if post:
            result = t
        else:
            params[name] = t
    return Function(n, params, result, body)


class Lower:
    """Lower a function to fresh value slots and terminating branches.

    Environments map immutable names to (slot, type) pairs. The same slot
    can have different bounds in the two arms of a comparison.
    """

    def __init__(self, functions, f):
        self.functions, self.f = functions, f
        self.labels = 0
        env = {}
        for i, (name, t) in enumerate(f.params.items()):
            env[name] = self.emit(t, "arg", i)
        self.block(f.body, env)

    def emit(self, t, op, *args):
        slot = self.f.slots
        self.f.slots += 1
        self.f.ir.append((op, slot, *args))
        return slot, t

    def expr(self, n, env):
        x = literal(n)
        if x is not None:
            need(LOW <= x <= HIGH, n, "literal outside i32")
            return self.emit(Type("i32", x, x), "const", x)
        if isinstance(n, ast.Constant) and type(n.value) is bool:
            x = int(n.value)
            return self.emit(Type("bool", x, x), "const", x)
        if isinstance(n, ast.Name):
            need(n.id in env, n, f"unknown local {n.id}")
            return env[n.id]
        if isinstance(n, ast.Call) and isinstance(n.func, ast.Name):
            name = n.func.id
            need(
                name not in env and name in self.functions,
                n,
                f"unknown function {name}",
            )
            callee = self.functions[name]
            need(
                not n.keywords and len(n.args) == len(callee.params),
                n,
                "incorrect arguments",
            )
            args = []
            for arg, (param, expected) in zip(n.args, callee.params.items()):
                slot, t = self.expr(arg, env)
                need(
                    t.fits(expected),
                    arg,
                    f"{name}.{param} requires {expected}, got {t}",
                )
                args.append(slot)
            # A caller sees the declared result bounds, even for forward calls.
            return self.emit(callee.result, "call", name, *args)
        if isinstance(n, ast.Compare) and len(n.ops) == 1 and type(n.ops[0]) in CMP:
            a, left = self.expr(n.left, env)
            b, right = self.expr(n.comparators[0], env)
            need(left.kind == right.kind == "i32", n, "comparison expects i32 operands")
            return self.emit(TYPES["bool"], CMP[type(n.ops[0])], a, b)
        if isinstance(n, ast.BinOp) and type(n.op) in OPS:
            a, left = self.expr(n.left, env)
            b, right = self.expr(n.right, env)
            need(left.kind == right.kind == "i32", n, "arithmetic expects i32 operands")
            op = OPS[type(n.op)]
            t = arithmetic_range(left, op, right)
            need(t.fits(TYPES["i32"]), n, f"cannot prove overflow safety for {op}: {t}")
            return self.emit(t, op, a, b)
        raise Error(n, f"unsupported expression: {type(n).__name__}")

    def block(self, body, env):
        for i, n in enumerate(body):
            if (
                isinstance(n, ast.AnnAssign)
                and isinstance(n.target, ast.Name)
                and n.value
            ):
                name = n.target.id
                valid_name(name, n)
                need(name not in env, n, "local is immutable")
                slot, t = self.expr(n.value, env)
                need(t.fits(annotation(n.annotation)), n, f"incorrect local type: {t}")
                env[name] = slot, t
                continue
            need(
                i == len(body) - 1,
                n,
                "only immutable typed bindings may precede a terminator",
            )
            if isinstance(n, ast.Return) and n.value:
                slot, t = self.expr(n.value, env)
                need(
                    t.fits(self.f.result),
                    n,
                    f"return requires {self.f.result}, got {t}",
                )
                self.f.ir.append(("ret", slot))
                return
            if isinstance(n, ast.If) and n.orelse:
                slot, t = self.expr(n.test, env)
                need(t.kind == "bool", n, "condition must be bool")
                self.labels += 1
                label = self.labels
                self.f.ir.append(("jz", slot, label))
                for yes, branch in [(True, n.body), (False, n.orelse)]:
                    if not yes:
                        self.f.ir.append(("label", label))
                    # Blocks always return. No local or narrowed fact crosses the join.
                    local = env.copy()
                    rule = bound(n.test)
                    if rule:
                        name, op, x = rule
                        idx, old = env[name]
                        narrowed = restrict(old, op if yes else INVERT[op], x)
                        need(narrowed.lo <= narrowed.hi, n, "unreachable branch")
                        local[name] = idx, narrowed
                    self.block(branch, local)
                return
            raise Error(n, "expected return or a final if with both branches returning")
        raise Error(self.f.node, "function must return a value on every path")


def analyze(source: str) -> dict[str, Function]:
    """Parse data only. Never import or execute the program as Python."""
    try:
        tree = ast.parse(source)
    except (SyntaxError, ValueError) as exc:
        err = Error(None, str(exc))
        err.line = getattr(exc, "lineno", 1) or 1
        err.column = getattr(exc, "offset", 1) or 1
        raise err from exc
    funcs = {}
    for node in tree.body:
        f = signature(node)
        need(node.name not in funcs, node, "duplicate function")
        funcs[node.name] = f
    main = funcs.get("main")
    need(
        main and not main.params and main.result.kind == "i32",
        tree,
        "expected def main() -> i32",
    )
    for f in funcs.values():
        Lower(funcs, f)
    # Reject cycles even in unused code. A recursive function must not
    # justify its result solely by assuming its own contract.
    done, active = set(), set()

    def visit(name):
        if name in done:
            return
        need(name not in active, funcs[name].node, "recursive call cycle unsupported")
        active.add(name)
        for ins in funcs[name].ir:
            if ins[0] == "call":
                visit(ins[2])
        active.remove(name)
        done.add(name)

    for name in funcs:
        visit(name)
    return funcs
