"""Accessible names in Peel views must survive the control's visual style.

`View::control_style` replaces the whole style, including a name set earlier by
`View::accessibility`. Set the name last, or in the style itself.
"""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "crates/bruhs-peel/src"
# Controls which already lose their name, by file and control key. Remove an
# entry when its call order is fixed.
KNOWN = {
    ("dock/agenda/notes/inline.rs", "agenda-delete"),
    ("dock/library/editor/note/page.rs", "knowledge-first-link"),
}
TOKEN = re.compile(
    r"""//[^\n]*|/\*.*?\*/|\b[bc]?r(?P<h>\#*)".*?"(?P=h)|"(?:\\.|[^"\\])*"|'(?:\\.[^']*|[^'\\])'""", re.S)
LEAF = re.compile(r"(?<![\w.])(?:peel::)?(?:button|label|heading)\s*\(")
CALL = re.compile(r"\s*\??\s*\.\s*(\w+)\s*(?:::<[^>]*>)?\(")


def masked(source):
    """Blank comments and literals while keeping every offset."""
    return TOKEN.sub(lambda m: re.sub(r"[^\n]", " ", m[0]), source)


def closing(code, start):
    depth = 0
    for i in range(start, len(code)):
        depth += (code[i] in "([{") - (code[i] in ")]}")
        if not depth:
            return i
    raise ValueError("Unclosed bracket")


def lost_names(source):
    """Yield the line and key of each control whose name is replaced."""
    code = masked(source)
    for leaf in LEAF.finditer(code):
        if re.search(r"\bfn\s+$", code[:leaf.start()][-20:]):
            continue
        end = closing(code, leaf.end() - 1)
        key = re.search(r'"([^"]*)"', source[leaf.end():end])
        calls, at = [], end + 1
        while call := CALL.match(code, at):
            calls.append(call[1])
            at = closing(code, call.end() - 1) + 1
        if "accessibility" in calls and "control_style" in calls[calls.index("accessibility"):]:
            yield source.count("\n", 0, leaf.start()) + 1, key[1] if key else ""


class AccessibleNames(unittest.TestCase):
    def test_a_style_set_after_the_name_is_found(self):
        source = '''
            button("delete", format!("Delete ({n})"), act(1)) // .accessibility("No")
                .accessibility("Delete (note")
                .width(78)
                .control_style(ControlStyle { radius: 7, ..Default::default() })
        '''
        self.assertEqual(list(lost_names(source)), [(2, "delete")])

    def test_a_name_set_last_or_in_the_style_is_kept(self):
        for source in (
            'button("a", "Delete", x).control_style(s).accessibility("Delete note")',
            'button("a", "Delete", x).control_style(ControlStyle { accessibility_label: n, ..s })',
            'row([label("a", "A").accessibility("B"), label("c", "C").control_style(s)])',
            '// button("a", "A", x).accessibility("B").control_style(s)',
        ):
            with self.subTest(source=source):
                self.assertEqual(list(lost_names(source)), [])

    def test_no_control_loses_its_accessible_name(self):
        lost = []
        for path in sorted(SOURCES.rglob("*.rs")):
            name = path.relative_to(SOURCES).as_posix()
            for line, key in lost_names(path.read_text(encoding="utf-8")):
                if (name, key) not in KNOWN:
                    lost.append(f"{name}:{line} {key}")
        self.assertEqual(lost, [], "Call accessibility after control_style, or set accessibility_label in the style")


if __name__ == "__main__":
    unittest.main()
