"""Per-process limits shared by GUI workers and direct library callers."""
import threading

RENDER_LOCK = threading.RLock()
