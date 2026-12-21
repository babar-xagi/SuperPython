"""Conservative bounds for the checked scalar arithmetic subset."""

from dataclasses import dataclass
from operator import add, mul, sub

LOW, HIGH = -(2**31), 2**31 - 1
ARITHMETIC = {"+": add, "-": sub, "*": mul}


@dataclass(frozen=True)
class Type:
    """A scalar kind and its inclusive lower and upper bounds."""

    kind: str
    lo: int
    hi: int

    def fits(self, expected: "Type") -> bool:
        """Every possible value must fit the destination, including endpoints."""
        return (
            self.kind == expected.kind
            and expected.lo <= self.lo <= self.hi <= expected.hi
        )

    def __str__(self):
        return f"{self.kind}[{self.lo}, {self.hi}]"


TYPES = {"i32": Type("i32", LOW, HIGH), "bool": Type("bool", 0, 1)}


def restrict(t: Type, op: str, x: int) -> Type:
    """Intersect a range with a guard. An inverted interval marks dead code."""
    lo, hi = t.lo, t.hi
    if op == "<":
        hi = min(hi, x - 1)
    elif op == "<=":
        hi = min(hi, x)
    elif op == ">":
        lo = max(lo, x + 1)
    elif op == ">=":
        lo = max(lo, x)
    elif op == "==":
        lo, hi = max(lo, x), min(hi, x)
    elif op == "!=":
        # A single interval cannot represent a hole. Only trim endpoints.
        lo, hi = lo + (lo == x), hi - (hi == x)
    return Type(t.kind, lo, hi)


def arithmetic_range(left: Type, op: str, right: Type) -> Type:
    """Compute the exact extrema over independent input intervals.

    Addition, subtraction and multiplication attain their extrema at corners.
    Use Python integers here so an overflowing target value survives long
    enough to be diagnosed. Division would require a different proof.
    """
    operation = ARITHMETIC[op]
    corners = [
        operation(a, b) for a in (left.lo, left.hi) for b in (right.lo, right.hi)
    ]
    return Type("i32", min(corners), max(corners))
