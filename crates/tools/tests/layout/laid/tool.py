#!/usr/bin/env python3
"""Doc  string."""

from a import b, c as d
import os, sys

X = {
    'a': 1,
    'b': [1, 2, 3],
}


def f(a, b: int = 1, *args, c=None, **kw) -> int:
    """One.

    Two."""
    if a == b and not c:
        return -1  # why
    elif x in (1,):
        pass
    else:
        with open('a') as f, open('b') as g:
            lambda x: x**2
    return a if b else (c)


@dec(1)
class A(B):
    x: int = 1

    async def g(self):
        async for i in self:
            yield i
        print(f"{x!r:>{w}} it's", 'it\'s "x"', rb'\x00', 'u', end='')
        t = 'ab'
        # last
        match t:
            case {'a': 1, **rest} | [_, *_]:
                ...
        try:
            raise X from None
        except* (A, B) as e:
            del e


if __name__ == '__main__':
    sys.exit(f(1))
