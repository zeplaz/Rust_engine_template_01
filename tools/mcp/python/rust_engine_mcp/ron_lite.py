"""Minimal RON → Python value parser for schema validation of grammar assets.

Supports: structs `(k: v, ...)`, lists `[...]`, quoted strings, ints/floats,
bools, bare identifiers (as strings). Not a full RON implementation.
"""

from __future__ import annotations

from typing import Any


class RonLiteError(ValueError):
    pass


class _Parser:
    def __init__(self, text: str) -> None:
        self.text = text
        self.i = 0
        self.n = len(text)

    def parse(self) -> Any:
        self._skip()
        val = self._value()
        self._skip()
        if self.i != self.n:
            raise RonLiteError(f"trailing input at {self.i}")
        return val

    def _peek(self) -> str:
        return self.text[self.i] if self.i < self.n else ""

    def _skip(self) -> None:
        while self.i < self.n:
            c = self.text[self.i]
            if c in " \t\r\n":
                self.i += 1
                continue
            if c == "/" and self.i + 1 < self.n and self.text[self.i + 1] == "/":
                while self.i < self.n and self.text[self.i] not in "\r\n":
                    self.i += 1
                continue
            if c == "/" and self.i + 1 < self.n and self.text[self.i + 1] == "*":
                self.i += 2
                while self.i + 1 < self.n and not (
                    self.text[self.i] == "*" and self.text[self.i + 1] == "/"
                ):
                    self.i += 1
                self.i = min(self.i + 2, self.n)
                continue
            break

    def _value(self) -> Any:
        self._skip()
        c = self._peek()
        if c == "(":
            return self._struct_or_tuple()
        if c == "[":
            return self._list()
        if c == '"':
            return self._string()
        if c in "-+0123456789.":
            return self._number()
        if c.isalpha() or c == "_":
            return self._ident()
        raise RonLiteError(f"unexpected {c!r} at {self.i}")

    def _struct_or_tuple(self) -> Any:
        """`(...)` is a map if first item looks like `key:`, else a tuple/list."""
        assert self.text[self.i] == "("
        start = self.i
        self.i += 1
        self._skip()
        if self._peek() == ")":
            self.i += 1
            return {}
        # Peek whether this is `key:` or a bare value.
        save = self.i
        try:
            _ = self._key()
            self._skip()
            is_struct = self._peek() == ":"
        except RonLiteError:
            is_struct = False
        self.i = save
        if is_struct:
            return self._finish_struct()
        self.i = start
        return self._tuple()

    def _finish_struct(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        while True:
            self._skip()
            if self._peek() == ")":
                self.i += 1
                return out
            key = self._key()
            self._skip()
            if self._peek() != ":":
                raise RonLiteError(f"expected ':' after key {key} at {self.i}")
            self.i += 1
            out[key] = self._value()
            self._skip()
            if self._peek() == ",":
                self.i += 1
                continue
            if self._peek() == ")":
                self.i += 1
                return out
            raise RonLiteError(f"expected ',' or ')' in struct at {self.i}")

    def _tuple(self) -> list[Any]:
        assert self.text[self.i] == "("
        self.i += 1
        out: list[Any] = []
        while True:
            self._skip()
            if self._peek() == ")":
                self.i += 1
                return out
            out.append(self._value())
            self._skip()
            if self._peek() == ",":
                self.i += 1
                continue
            if self._peek() == ")":
                self.i += 1
                return out
            raise RonLiteError(f"expected ',' or ')' in tuple at {self.i}")

    def _key(self) -> str:
        self._skip()
        if self._peek() == '"':
            return self._string()
        start = self.i
        while self.i < self.n and (self.text[self.i].isalnum() or self.text[self.i] == "_"):
            self.i += 1
        if start == self.i:
            raise RonLiteError(f"expected key at {self.i}")
        return self.text[start : self.i]

    def _list(self) -> list[Any]:
        assert self.text[self.i] == "["
        self.i += 1
        out: list[Any] = []
        while True:
            self._skip()
            if self._peek() == "]":
                self.i += 1
                return out
            out.append(self._value())
            self._skip()
            if self._peek() == ",":
                self.i += 1
                continue
            if self._peek() == "]":
                self.i += 1
                return out
            raise RonLiteError(f"expected ',' or ']' in list at {self.i}")

    def _string(self) -> str:
        assert self.text[self.i] == '"'
        self.i += 1
        chars: list[str] = []
        while self.i < self.n:
            c = self.text[self.i]
            if c == '"':
                self.i += 1
                return "".join(chars)
            if c == "\\" and self.i + 1 < self.n:
                chars.append(self.text[self.i + 1])
                self.i += 2
                continue
            chars.append(c)
            self.i += 1
        raise RonLiteError("unterminated string")

    def _number(self) -> int | float:
        start = self.i
        if self._peek() in "+-":
            self.i += 1
        while self.i < self.n and self.text[self.i].isdigit():
            self.i += 1
        if self._peek() == ".":
            self.i += 1
            while self.i < self.n and self.text[self.i].isdigit():
                self.i += 1
            return float(self.text[start : self.i])
        if self._peek() in "eE":
            self.i += 1
            if self._peek() in "+-":
                self.i += 1
            while self.i < self.n and self.text[self.i].isdigit():
                self.i += 1
            return float(self.text[start : self.i])
        return int(self.text[start : self.i])

    def _ident(self) -> Any:
        start = self.i
        while self.i < self.n and (self.text[self.i].isalnum() or self.text[self.i] == "_"):
            self.i += 1
        word = self.text[start : self.i]
        if word == "true":
            return True
        if word == "false":
            return False
        if word == "None" or word == "null":
            return None
        if word == "Some":
            self._skip()
            if self._peek() != "(":
                raise RonLiteError(f"expected '(' after Some at {self.i}")
            self.i += 1
            inner = self._value()
            self._skip()
            if self._peek() != ")":
                raise RonLiteError(f"expected ')' after Some(...) at {self.i}")
            self.i += 1
            return inner
        return word


def loads(text: str) -> Any:
    return _Parser(text).parse()


def load_path(path: str | Any) -> Any:
    from pathlib import Path

    return loads(Path(path).read_text(encoding="utf-8"))
