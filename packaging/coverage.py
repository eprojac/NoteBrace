#!/usr/bin/env python3
"""Says which lines of NoteBrace no test runs, and fails when there is one.

packaging/coverage.py [--list] REPORT...

A report is what `cargo llvm-cov --lcov` writes on one system. Some lines are for one system only, so it takes
the reports of several: a line counts as run when the tests of one of them run it. `--list` prints every line
that is not run, and not only how many there are in each file. The tests themselves are not counted.

A function that no test may run, because the system would ask whoever is at the screen, has the line
`// Not run by the tests: <why>` above it. Its lines are not counted, and are named with the reason every time.
"""

import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Tests, and programs that are run by hand to make files of the repository.
NOT_COUNTED = re.compile(r"(^|/)(tests|examples|benches)/|(^|/)(\w+_)?tests\.rs$")
LEFT_OUT = re.compile(r"^\s*// Not run by the tests: (.+)$")


def read(report: str, lines):
    """Adds how often the tests ran each line of each file."""
    file = None
    for row in Path(report).read_text(encoding="utf-8").splitlines():
        kind, _, rest = row.partition(":")
        if kind == "SF":
            # As it is named in the repository, whatever folder that was in on the other computer.
            found = re.search(r"^(?:.*/)?((?:apps|crates)/[^/]+/(?:src|tests|examples|benches)/.*\.rs)$", rest.replace("\\", "/"))
            file = found[1] if found and not NOT_COUNTED.search(found[1]) else None
        elif kind == "DA" and file:
            number, count = rest.split(",")[:2]
            lines[file][int(number)] += int(count)


def in_tests(file: str) -> set[int]:
    """The lines of `mod tests` in a file. cargo fmt puts its last bracket at the start of a line."""
    inside, found = False, set()
    text = (ROOT / file).read_text(encoding="utf-8").splitlines()
    for number, line in enumerate(text, 1):
        if line.startswith(("#[cfg(test)]", "#[cfg(all(test")) and number < len(text) and re.match(r"(pub )?mod \w+ \{", text[number]):
            inside = True
        if inside:
            found.add(number)
            inside = line != "}"
    return found


def left_out(file: str) -> dict[int, str]:
    """The lines of the functions marked as never run by the tests, with the reason."""
    found, reason, end = {}, None, None
    text = (ROOT / file).read_text(encoding="utf-8").splitlines()
    for number, line in enumerate(text, 1):
        marked = LEFT_OUT.match(line)
        if marked:
            reason, end = marked[1], None
        elif reason and end is None:
            if line.lstrip().startswith(("#[", "///")):
                continue
            head = re.match(r"(\s*)(pub(\([\w:]+\))? )?(const )?(async )?(unsafe )?fn \w", line)
            if not head:
                sys.exit(f"coverage.py: {file}:{number - 1}: the mark is not above a function")
            end = head[1] + "}"
        if reason and end is not None:
            found[number] = reason
            if line == end:
                reason = None
    return found


def spans(numbers) -> str:
    """`3, 7-9` for 3, 7, 8, 9."""
    out = []
    for n in sorted(numbers):
        if out and out[-1][1] == n - 1:
            out[-1][1] = n
        else:
            out.append([n, n])
    return ", ".join(str(a) if a == b else f"{a}-{b}" for a, b in out)


def main():
    arguments = sys.argv[1:]
    every = "--list" in arguments
    reports = [a for a in arguments if a != "--list"]
    if not reports:
        sys.exit(__doc__)
    lines = defaultdict(lambda: defaultdict(int))
    for report in reports:
        read(report, lines)
    total = run = 0
    by_hand = []
    for file in sorted(lines):
        tests, reasons = in_tests(file), left_out(file)
        for reason in dict.fromkeys(reasons.values()):
            numbers = [n for n in lines[file] if reasons.get(n) == reason]
            by_hand.append(f"{file}: {spans(numbers)}, because {reason}")
        counted = {n: c for n, c in lines[file].items() if n not in tests and n not in reasons}
        missing = [n for n, c in counted.items() if not c]
        total += len(counted)
        run += len(counted) - len(missing)
        if missing:
            print(f"{file}: {spans(missing)}" if every else f"{len(missing):5} of {len(counted):5}  {file}")
    if not total:
        sys.exit("coverage.py: there is nothing in these reports")
    for line in by_hand:
        print(f"Not counted: {line}")
    # Rounded down, so that 100 stands only where it is true.
    print(f"The tests run {run} of {total} lines: {int(10000 * run / total) / 100:.2f} %")
    if run != total:
        sys.exit(1)


main()
