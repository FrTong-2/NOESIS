"""Optional host adapter. No inference or model calls inside NVM."""
from collections import deque
from dataclasses import dataclass
from fractions import Fraction
from math import prod
from typing import Protocol
from .core import Graph, check
from .machine import VM, Limits, Trap


@dataclass(frozen=True)
class Tensor:
    """Dense integer values, row-major order. Rank one represents a vector."""
    shape: tuple[int, ...]
    values: tuple[int, ...]

    def __post_init__(self):
        check(isinstance(self.shape, tuple) and all(type(n) is int and n > 0 for n in self.shape), "shape")
        check(isinstance(self.values, tuple) and len(self.values) == prod(self.shape)
              and all(type(n) is int for n in self.values), "values")

    def at(self, *indices):
        check(len(indices) == len(self.shape), "rank")
        slot = 0
        for n, k in zip(self.shape, indices):
            check(type(k) is int and 0 <= k < n, "index")
            slot = slot*n + k
        return self.values[slot]


@dataclass(frozen=True)
class Prediction:
    candidate: Graph
    weight: Fraction
    source: str

    def __post_init__(self):
        check(isinstance(self.weight, Fraction) and 0 <= self.weight <= 1, "weight")


class Proposer(Protocol):
    def __call__(self, goal: tuple[int, ...]) -> list[Prediction]: ...


@dataclass(frozen=True)
class Observation:
    status: str
    actual: bytes | None
    detail: str


def assess(prediction, inputs, expected, limits=Limits(steps=10000)):
    """Verification is scoped to one test vector. An unknown oracle is not a failed run."""
    if expected is None:
        return Observation("unknown", None, "no oracle")
    try:
        actual = VM(prediction.candidate, inputs, limits=limits).run()
    except Trap as error:
        return Observation("trap", None, str(error))
    return Observation("match" if actual == expected else "mismatch", actual, "single test")


def similarity(a, b):
    """Exact normalized L1 similarity of integer embeddings, not logical equivalence."""
    check(len(a) == len(b) and len(a) > 0, "shape")
    return Fraction(1, 1 + sum(abs(x-y) for x, y in zip(a, b)))


def search(propose: Proposer, goal, cases, *, limits=Limits(steps=10000)):
    """Bounded candidates are tested deterministically, preserving provenance."""
    ranked = sorted(propose(tuple(goal)), key=lambda p: p.weight, reverse=True)
    cases = [(tuple(inputs), want) for inputs, want in cases]
    return [(p, tuple(assess(p, inputs, want, limits) for inputs, want in cases)) for p in ranked]


def distribution(candidates):
    """Normalize nonnegative weights without sampling or treating them as truth."""
    candidates = tuple(candidates)
    total = sum(p.weight for p in candidates)
    check(total > 0, "zero mass")
    return tuple((p, p.weight/total) for p in candidates)


@dataclass(frozen=True, order=True)
class Fact:
    """A directed transition accepted by a trusted caller with an evidence reference."""
    start: int
    action: int
    end: int
    evidence: str

    def __post_init__(self):
        check(all(type(x) is int for x in (self.start, self.action, self.end)), "non-integer relation")
        check(isinstance(self.evidence, str) and bool(self.evidence.strip()), "missing evidence")


class Memory:
    """Finite open-world transition graph. Hypotheses never participate in verified routes."""
    def __init__(self):
        self._facts = set()
        self._estimates = {}

    def accept(self, fact):
        check(isinstance(fact, Fact), "fact required")
        self._facts.add(fact)

    def predict(self, start, action, end, membership):
        check(isinstance(membership, Fraction) and 0 <= membership <= 1, "membership")
        self._estimates[start, action, end] = membership

    def conjunction(self, triples):
        """Gödel fuzzy conjunction. Missing membership is unknown."""
        scores = [self._estimates.get(tuple(t)) for t in triples]
        return None if None in scores else min(scores, default=Fraction(1))

    def plan(self, start, goal, allowed, depth):
        """Shortest allowed path within depth, with deterministic tie breaking."""
        check(type(depth) is int and depth >= 0, "negative depth")
        allowed = frozenset(allowed)
        links = {}
        for fact in sorted(self._facts):
            if fact.action in allowed:
                links.setdefault(fact.start, []).append(fact)
        queue, seen = deque([(start, ())]), {start}
        while queue:
            vertex, route = queue.popleft()
            if vertex == goal:
                return route
            if len(route) < depth:
                for fact in links.get(vertex, ()):
                    if fact.end not in seen:
                        seen.add(fact.end)
                        queue.append((fact.end, route + (fact,)))
        return None

    def verify(self, route, start, goal, allowed, depth):
        if route is None or len(route) > depth:
            return False
        here = start
        for fact in route:
            if fact not in self._facts or fact.start != here or fact.action not in allowed:
                return False
            here = fact.end
        return here == goal
