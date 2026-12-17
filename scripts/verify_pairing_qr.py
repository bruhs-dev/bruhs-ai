# /// script
# requires-python = ">=3.11"
# dependencies = ["zxing-cpp==3.2.2"]
# ///
"""Check pairing QR symbols against local reference charts and an independent reader."""

import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import tempfile

import zxingcpp

ENCODER = Path(__file__).resolve().parents[1] / "crates/bruhs-models/src/qr.rs"
LEVELS = "LMQH"
PAIR = b"https://desk.invalid/#pair=" + b"Ab3_9-z" * 6 + b"A"


def charts(directory):
    """Read DENSO's four version lists and Thonky's block breakdown."""
    capacities = {}
    for start in (1, 11, 21, 31):
        page = directory / f"versionPage{start}_{start + 9}.html"
        for row in re.split(r'class="dataMap(?:Odd|Even)"', page.read_text())[1:]:
            cells = re.findall(r'<div class="cell\d">(.*?)</div>', row, re.S)
            version = int(cells[0])
            side = 17 + 4 * version
            if len(cells) != 8 or cells[1] != f"{side}x{side}":
                raise ValueError(f"Check DENSO columns for version {version}")
            columns = [re.sub(r"<br[^>]*>", " ", c).replace(",", "").split() for c in cells[2:7]]
            for level, *values in zip(*columns, strict=True):
                key = (version, level)
                if key in capacities:
                    raise ValueError(f"Duplicate DENSO row {key}")
                capacities[key] = tuple(map(int, values))

    blocks = {}
    page = (directory / "blocks.html").read_text()
    for row in re.findall(r"<tr\b[^>]*>(.*?)</tr>", page, re.S):
        cells = re.findall(r"<td\b[^>]*>(.*?)</td>", row, re.S)
        if not cells or not re.fullmatch(r"\d+-[LMQH]", cells[0]):
            continue
        version, level = cells[0].split("-")
        key = (int(version), level)
        if key in blocks:
            raise ValueError(f"Duplicate block row {key}")
        data, parity, first, short, second, long = (int(x.strip() or "0") for x in cells[1:7])
        if (min(first, short, parity) <= 0 or second < 0
                or long != (short + 1 if second else 0)
                or data != first * short + second * long):
            raise ValueError(f"Invalid block groups for {key}")
        blocks[key] = (data, parity, first + second)

    expected = {(v, level) for v in range(1, 41) for level in LEVELS}
    for name, table in (("capacity", capacities), ("blocks", blocks)):
        if expected != table.keys():
            raise ValueError(f"Unexpected or missing {name} rows {expected ^ table.keys()}")
    for key, (bits, numeric, alpha, binary) in capacities.items():
        data, parity, count = blocks[key]
        if bits != data * 8:
            raise ValueError(f"Charts disagree about data size for {key}")
        # Bound allocations before passing any lengths to the encoder.
        if not 0 < binary <= alpha <= numeric <= bits < (17 + 4 * key[0]) ** 2:
            raise ValueError(f"Invalid capacity limits for {key}")
        yield (*key, data, parity, count, numeric, alpha, binary)


# Compile a temporary copy so the probe can check private layout calculations
# without exporting test hooks or adding a dependency to the product.
PROBE = r"""
fn main() {
    use std::io::{stdin, stdout, Write};
    let mut out = stdout().lock();
    for line in stdin().lines() {
        let line = line.unwrap();
        let mut fields = line.split_whitespace();
        let v: u8 = fields.next().unwrap().parse().unwrap();
        let level = match fields.next().unwrap() {
            "L" => QrEcc::Low, "M" => QrEcc::Medium,
            "Q" => QrEcc::Quartile, "H" => QrEcc::High, _ => unreachable!(),
        };
        let mut number = || fields.next().unwrap().parse::<usize>().unwrap();
        assert_eq!(data_codewords(v, level), number(), "data v{v} {level:?}");
        assert_eq!(ecc_per_block(v, level), number(), "parity v{v} {level:?}");
        assert_eq!(block_count(v, level), number(), "blocks v{v} {level:?}");
        for unit in ["7", "X", "y"] {
            let limit = number();
            let fits = |n| Segment::of(&unit.repeat(n)).fits(v, level);
            assert!(fits(limit) && !fits(limit + 1), "capacity v{v} {level:?} {unit}");
        }
        let code = QrCode::encode_text(fields.next().unwrap(), level).unwrap();
        assert_eq!((code.version(), code.ecc()), (v, level));
        assert_eq!(code.size(), 17 + 4 * usize::from(v));
        let mut pixels = Vec::new();
        for y in 0..code.size() {
            for x in 0..code.size() {
                pixels.push(if code.module(x, y) { 0 } else { 255 });
            }
        }
        out.write_all(&pixels).unwrap();
    }
}
"""


def decode(pixels, side, payload, level, label):
    # Two pixels per module with four quiet modules around the symbol.
    width = (side + 8) * 2
    white = b"\xff" * 8
    image = bytearray(white * width)
    for start in range(0, len(pixels), side):
        row = bytearray(width)
        row[:8] = row[-8:] = white
        row[8:-8:2] = row[9:-8:2] = pixels[start:start + side]
        image.extend(row * 2)
    image.extend(white * width)
    result = zxingcpp.read_barcode(memoryview(image).cast("B", (width, width)),
                                   formats=zxingcpp.BarcodeFormat.QRCode)
    if not result or not result.valid or result.bytes != payload or result.ec_level != level:
        raise ValueError(f"QR payload or correction level mismatch for {label}")


def verify(rows):
    cases = []
    for row in rows:
        version, level, *_, size = row
        seed = f"bruhs-{version}-{level}".encode()
        payload = b"x" + hashlib.shake_256(seed).hexdigest(size).encode()[:size - 1]
        cases.append((row, payload))
    pairing = min(row for row in rows if row[1] == "M" and row[-1] >= len(PAIR))
    cases.append((pairing, PAIR))
    requests = b"".join(" ".join(map(str, row)).encode() + b" " + payload + b"\n"
                        for row, payload in cases)
    with tempfile.TemporaryDirectory() as work:
        probe = Path(work) / "encode"
        subprocess.run(["rustc", "--edition=2021", "-O", "-", "-o", probe],
                       input=(ENCODER.read_text() + "\n" + PROBE).encode(), check=True)
        output = subprocess.check_output([probe], input=requests)
    offset = 0
    for (version, level, *_), payload in cases:
        side = 17 + 4 * version
        end = offset + side * side
        pixels = bytearray(output[offset:end])
        offset = end
        decode(pixels, side, payload, level, f"{version}-{level}")
        if payload == PAIR:
            pixels[-1] ^= 255
            decode(pixels, side, payload, level, "damaged pairing link")
    if offset != len(output):
        raise ValueError("Unexpected number of symbol pixels")
    print(f"Verified {len(rows)} layouts, three capacity boundaries each, "
          "and the intact and damaged pairing link.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="local chart files listed in CONTRIBUTING.md")
    verify(list(charts(parser.parse_args().directory)))
