"""Watch dependency trees and give live literals a direct macOS vnode notification."""

from contextlib import closing
import os
from pathlib import Path
import queue
import select
import sys
import threading


def signature(path):
    try:
        info = path.stat()
        return info.st_ino, info.st_size, info.st_mtime_ns
    except FileNotFoundError:
        return None


def direct(paths, pending, stop, ready):
    """FSEvents coalesces saves. kqueue also wakes on ordinary in-place edits."""
    descriptors = {}
    try:
        with closing(select.kqueue()) as events:
            flags = select.KQ_NOTE_WRITE | select.KQ_NOTE_RENAME | select.KQ_NOTE_DELETE
            while not stop.is_set():
                for path in paths:
                    if path in descriptors.values():
                        continue
                    try:
                        fd = os.open(path, os.O_EVTONLY)
                    except FileNotFoundError:
                        continue
                    descriptors[fd] = path
                    event = select.kevent(
                        fd,
                        filter=select.KQ_FILTER_VNODE,
                        flags=select.KQ_EV_ADD | select.KQ_EV_CLEAR,
                        fflags=flags,
                    )
                    events.control([event], 0)
                ready.set()
                changes = events.control(None, len(paths), 0.25)
                for event in changes:
                    path = descriptors[event.ident]
                    if event.fflags & (select.KQ_NOTE_RENAME | select.KQ_NOTE_DELETE):
                        os.close(event.ident)
                        del descriptors[event.ident]
                    pending.put({(2, str(path))})
    except OSError:
        # The recursive watcher remains responsible for atomic replacements and new files.
        pass
    finally:
        ready.set()
        for fd in descriptors:
            os.close(fd)


def watch(paths, literals, timeout=0.25):
    from watchfiles import watch as changes

    paths = [p for p in paths if p.exists()]
    stop = threading.Event()
    pending = queue.Queue()
    if sys.platform != "darwin" or not literals:
        yield from changes(
            *paths, step=2, debounce=16, yield_on_timeout=True, rust_timeout=int(timeout * 1000)
        )
        return

    literals = {p.resolve() for p in literals}
    seen = {p: signature(p) for p in literals}
    ready = threading.Event()
    subscribed = threading.Event()
    worker = threading.Thread(target=direct, args=(literals, pending, stop, ready), daemon=True)

    def recursive():
        try:
            for batch in changes(
                *paths, step=2, debounce=16, stop_event=stop, yield_on_timeout=True, rust_timeout=250
            ):
                subscribed.set()
                if batch:
                    pending.put(batch)
        except Exception as error:
            pending.put(error)
            subscribed.set()

    tree = threading.Thread(target=recursive, daemon=True)
    worker.start()
    tree.start()
    ready.wait()
    subscribed.wait()
    try:
        yield set()
        while True:
            try:
                batch = pending.get(timeout=timeout)
            except queue.Empty:
                yield set()
                continue
            if isinstance(batch, Exception):
                raise batch
            result = set()
            for event, name in batch:
                path = Path(name).resolve()
                if path in literals:
                    current = signature(path)
                    if current == seen[path]:
                        continue
                    seen[path] = current
                    if not current or not current[1]:
                        continue
                result.add((event, name))
            if result:
                yield result
    finally:
        stop.set()
        worker.join(timeout=1)
        tree.join(timeout=1)
