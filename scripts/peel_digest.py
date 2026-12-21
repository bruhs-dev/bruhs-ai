"""Compare CPU captures across the desktop runners without shipping whole image sets."""
import hashlib
import sys

from peel_cli import FILES, OUT
from check_coordinator import lock


def digest(directory):
    return ",".join(hashlib.sha256((directory / name).read_bytes()).hexdigest() for name in FILES)


if __name__ == "__main__":
    with lock(OUT.parent / "lock"):
        actual = digest(OUT)
    if len(sys.argv) == 1:
        print("digest=" + actual)
    elif actual != sys.argv[1]:
        expected = sys.argv[1].split(",")
        if len(expected) != len(FILES):
            sys.exit("Incomplete reference digest")
        changed = [name for name, old, new in zip(FILES, expected, actual.split(",")) if old != new]
        sys.exit("Gallery differs across hosts in " + ", ".join(changed))
