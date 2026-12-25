"""Why a run of the machine ended."""
from __future__ import annotations

from dataclasses import dataclass, field


@dataclass
class Outcome:
    kind: str                       # APP_ENTERED RESET_REQUESTED HANG FAULT LIMIT STOPPED
    pc: int = 0
    detail: str = ''
    handoff: dict = field(default_factory=dict)

    def __repr__(self):
        return 'Outcome(%s pc=%08X %s)' % (self.kind, self.pc, self.detail)
