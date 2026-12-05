"""One error boundary for desktop action callbacks before a worker is submitted."""
from __future__ import annotations

from concurrent.futures import CancelledError
from functools import wraps
import traceback
from typing import Callable, ParamSpec, Protocol, TypeVar, cast

from .logging_support import redact, write_exception

P = ParamSpec('P')
R = TypeVar('R')


class AlertReceiver(Protocol):
    def alert(self, error: object) -> None: ...


def ui_action(callback: Callable[P, R]) -> Callable[P, R | None]:
    @wraps(callback)
    def guarded(*args: P.args, **kwargs: P.kwargs) -> R | None:
        try:
            return callback(*args, **kwargs)
        except CancelledError:
            return None
        except Exception as exc:
            write_exception(traceback.format_exc())
            receiver = cast(AlertReceiver, args[0])
            receiver.alert(redact(f'{type(exc).__name__}: {exc}'))
            return None
    return guarded
