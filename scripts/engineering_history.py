"""Local run history. The Workbench reads only the bounded summary columns."""

from contextlib import closing
import json
from pathlib import Path
import sqlite3
import tempfile
import time

from local_checks import workspace

ROOT = Path("target/engineering")
DB = ROOT / "history.sqlite3"


def begin(kind):
    ROOT.mkdir(mode=0o700, parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix=kind + "-", dir=ROOT))
    print(folder / "report.json", flush=True)
    return folder, {"kind": kind, "started": int(time.time()), "source": workspace()}


def record(folder, report, status, summary):
    report.update(status=status, summary=summary, finished=int(time.time()))
    path = folder / "report.json"
    path.write_text(json.dumps(report, indent=2) + "\n")
    src = report["source"]
    with closing(sqlite3.connect(DB, timeout=10)) as db, db:
        db.execute("""CREATE TABLE IF NOT EXISTS runs (
            id TEXT PRIMARY KEY, kind TEXT NOT NULL, finished INTEGER NOT NULL,
            revision TEXT NOT NULL, pending TEXT NOT NULL, status TEXT NOT NULL,
            summary TEXT NOT NULL)""")
        db.execute("INSERT INTO runs VALUES (?, ?, ?, ?, ?, ?, ?)",
                   (folder.name, report["kind"], report["finished"], src["commit"],
                    src["pending_sha256"], status, summary[:1600]))
    print(status, summary[:1600], flush=True)


def previous(kind, source=None):
    if DB.exists():
        with closing(sqlite3.connect(DB)) as db:
            query = "SELECT id FROM runs WHERE kind=?"
            params = [kind]
            if source:
                query += " AND revision=? AND pending=?"
                params.extend([source["commit"], source["pending_sha256"]])
            for (name,) in db.execute(query + " ORDER BY rowid DESC LIMIT 100", params):
                if Path(name).name != name or not name.startswith(kind + "-"):
                    continue
                path = ROOT / name / "report.json"
                if path.is_file() and path.resolve().is_relative_to(ROOT.resolve()):
                    yield json.loads(path.read_text())
