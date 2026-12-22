"""Undo and redo over one JSON-like value. Shared by the Studio's kit and vehicle documents."""

from __future__ import annotations

from copy import deepcopy


class UndoDocument:
    def __init__(self, value: dict):
        self.value = deepcopy(value)
        self._undo: list[dict] = []
        self._redo: list[dict] = []
        self._merge = None

    def change(self, mutate, *, merge=None) -> bool:
        """Apply ``mutate(value)`` as one undo step. Calls sharing ``merge`` extend one step."""
        trial = deepcopy(self.value)
        mutate(trial)
        if trial == self.value:
            return False
        if merge is None or merge != self._merge:
            self._undo.append(self.value)
        self._merge = merge
        self._redo.clear()
        self.value = trial
        return True

    def seal(self) -> None:
        """End a drag or typing run, so the next edit starts a new undo step."""
        self._merge = None

    def undo(self) -> bool:
        return self._travel(self._undo, self._redo)

    def redo(self) -> bool:
        return self._travel(self._redo, self._undo)

    def _travel(self, source, target) -> bool:
        if not source:
            return False
        target.append(self.value)
        self.value = source.pop()
        self._merge = None
        return True

    @property
    def can_undo(self) -> bool:
        return bool(self._undo)

    @property
    def can_redo(self) -> bool:
        return bool(self._redo)
