"""Bake the shared SVGs for UIKit at 3x using librsvg's rsvg-convert."""
import re
import subprocess
from pathlib import Path

CRATES = Path(__file__).resolve().parents[1] / "crates"


def bake(name, svg, width, height):
    output = CRATES / "bruhs-peel/assets" / f"{name}@3x.png"
    output.parent.mkdir(exist_ok=True)
    output.write_bytes(subprocess.check_output(
        ["rsvg-convert", "-w", str(width * 3), "-h", str(height * 3)],
        input=svg.encode(),
    ))


def main():
    art = (CRATES / "bruhs-mobile/src/companion/pairing.svg").read_text()
    mark = (CRATES / "bruhs-desktop/assets/bruhs.svg").read_text()
    bake("brand", mark, 52, 52)
    bake("offline", (CRATES / "bruhs-mobile/src/companion/offline.svg").read_text(), 180, 112)
    brand = mark.replace(
        "<svg ", '<svg x="86" y="41" width="56" height="56" ', 1
    )
    bake("pairing", art.replace("<!--brand-->", brand), 252, 144)
    bake("bot", (CRATES / "bruhs-ui/assets/icons/bot.svg").read_text(), 34, 34)
    icons = (CRATES / "bruhs-ui/src/icons.rs").read_text()
    for name in ("camera", "chevron-right", "copy", "shield-check", "search", "square-pen",
                 "message-square", "gauge", "settings", "monitor", "git-branch", "chevron-down", "pin",
                 "check", "loader", "circle-alert", "message-circle-question", "folder",
                 "chevron-left", "file-diff", "ellipsis", "arrow-up", "refresh-cw", "clock", "activity", "folder-tree", "help-circle",
                 "mic", "square", "x", "paperclip", "lock-keyhole", "eye", "send", "file-plus", "sun", "moon", "server", "plus",
                 "list-checks", "triangle-alert", "bookmark", "square-terminal"):
        match = re.search(rf'"{name}\.svg"\s*=>\s*br#"(.*?)"#;', icons, re.S)
        svg = match[1] if match else (CRATES / f"bruhs-ui/assets/icons/{name}.svg").read_text()
        size = 22 if name in {"message-square", "gauge", "settings"} else 16
        if name in {"chevron-left", "arrow-up", "clock", "ellipsis", "mic", "paperclip"}:
            size = 20
        bake(name, svg, size, size)
    for name in ("openai", "claude", "cursor", "antigravity", "grok", "opencode"):
        bake(name, (CRATES / f"bruhs-desktop/assets/logos/{name}.svg").read_text(), 14, 14)


if __name__ == "__main__":
    main()
