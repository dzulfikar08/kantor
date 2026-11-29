#!/usr/bin/env python3
"""Generate the turned-objects fixtures (issue #3; CC0, synthetic, standard
library only): tests/corpus/xls/turned.xls and turned.ods, an .xlsx written
here (in memory) as LibreOffice saves it.

Sheet "Sketch" (default 64 px columns, 20 px rows), each object named:
  - "Can 90": a `can` 160 x 80 px turned 90°, anchored B2:D10 by its
    turned box (80 x 160).
  - "Can 45": a `can` 160 x 80 px turned exactly 45° (its own box, E2:G6).
  - "Can 225": the same turned 225° (I2:K6).
  - "Group 90": a group (a `can` and an orange `snip1Rect` tab) 128 x 80
    turned 90°, anchored B12:C18.
  - "Picture 90": a 128 x 60 picture (green stripe left, red over blue)
    turned 90°, anchored E12:F18 (roughly 60 x 128).
  - "Picture flipped": the picture flipped across (G13:I15).
  - "Arrow 30": a `rightArrow` 128 x 40 turned 30° (its own box, J14:L16).

    python3 scripts/corpus/gen_turned.py [LO_APPIMAGE]   # default ~/.cache/lo/lo.AppImage

LibreOffice output carries timestamps, so bytes differ between runs.

LibreOffice (25.8) quirks seen in its output, which the tests allow for:
  - it reads the .xlsx's exactly-45° and 225° cans with their sides swapped
    (Excel doesn't swap at the diagonals), so in the .ods they are 80 x 160;
  - its .xls anchors turned objects by their own box, where Excel (OfficeArt)
    anchors objects turned 45° up to 135° by the box turned a quarter; its
    own .xls import swaps, so its round trip lies flat. The .xls is used for
    turns only, not anchors;
  - it turns a group's members one by one (the group itself isn't turned),
    and drops the picture's flip in .xls (keeps it in .ods as style:mirror).
"""

from __future__ import annotations

import io
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
XDR = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
E = 9525  # EMU per px
STAMP = (2026, 11, 29, 0, 0, 0)


def png(w: int, h: int) -> bytes:
    """Green stripe on the left fifth, red top half, blue bottom half."""
    rows = b""
    for y in range(h):
        row = b"\x00"
        for x in range(w):
            if x < w // 5:
                row += bytes((0, 160, 0))
            elif y < h // 2:
                row += bytes((220, 30, 30))
            else:
                row += bytes((30, 60, 220))
        rows += row

    def chunk(t: bytes, d: bytes) -> bytes:
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


def px(c1: int, r1: int, x1: int, y1: int, c2: int, r2: int, x2: int, y2: int) -> tuple:
    return (c1, r1, x1, y1, c2, r2, x2, y2)


def anchor(a: tuple, body: str) -> str:
    c1, r1, x1, y1, c2, r2, x2, y2 = a
    return (
        f'<xdr:twoCellAnchor editAs="oneCell"><xdr:from><xdr:col>{c1}</xdr:col><xdr:colOff>{x1 * E}</xdr:colOff>'
        f"<xdr:row>{r1}</xdr:row><xdr:rowOff>{y1 * E}</xdr:rowOff></xdr:from><xdr:to><xdr:col>{c2}</xdr:col>"
        f"<xdr:colOff>{x2 * E}</xdr:colOff><xdr:row>{r2}</xdr:row><xdr:rowOff>{y2 * E}</xdr:rowOff></xdr:to>"
        f"{body}<xdr:clientData/></xdr:twoCellAnchor>"
    )


def sp(i: int, name: str, xfrm: str, w: int, h: int, prst: str, fill: str = "FFFFFF") -> str:
    return (
        f'<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{i}" name="{name}"/><xdr:cNvSpPr/></xdr:nvSpPr>'
        f'<xdr:spPr><a:xfrm{xfrm}><a:off x="0" y="0"/><a:ext cx="{w * E}" cy="{h * E}"/></a:xfrm>'
        f'<a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill>'
        f'<a:ln w="19050"><a:solidFill><a:srgbClr val="1F3864"/></a:solidFill></a:ln></xdr:spPr>'
        f'<xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></xdr:txBody></xdr:sp>'
    )


def child(i: int, name: str, x: int, y: int, w: int, h: int, prst: str, fill: str) -> str:
    return (
        f'<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{i}" name="{name}"/><xdr:cNvSpPr/></xdr:nvSpPr>'
        f'<xdr:spPr><a:xfrm><a:off x="{x * E}" y="{y * E}"/><a:ext cx="{w * E}" cy="{h * E}"/></a:xfrm>'
        f'<a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill>'
        f'<a:ln w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></xdr:spPr></xdr:sp>'
    )


def pic(i: int, name: str, xfrm: str, w: int, h: int) -> str:
    return (
        f'<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{i}" name="{name}"/><xdr:cNvPicPr/></xdr:nvPicPr>'
        f'<xdr:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>'
        f'<xdr:spPr><a:xfrm{xfrm}><a:off x="0" y="0"/><a:ext cx="{w * E}" cy="{h * E}"/></a:xfrm>'
        f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>'
    )


def xlsx() -> bytes:
    group = (
        f'<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id="10" name="Group 90"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr>'
        f'<a:xfrm rot="5400000"><a:off x="0" y="0"/><a:ext cx="{128 * E}" cy="{80 * E}"/><a:chOff x="0" y="0"/>'
        f'<a:chExt cx="{128 * E}" cy="{80 * E}"/></a:xfrm></xdr:grpSpPr>'
        + child(11, "Group can", 0, 20, 128, 60, "can", "FFFFFF")
        + child(12, "Group tab", 44, 0, 40, 20, "snip1Rect", "FFC000")
        + "</xdr:grpSp>"
    )
    drawing = (
        f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}" xmlns:r="{R}">'
        # Turned boxes are centred where the shape's own box is.
        + anchor(px(1, 1, 0, 0, 2, 9, 16, 0), sp(2, "Can 90", ' rot="5400000"', 160, 80, "can"))
        + anchor(px(4, 1, 0, 0, 6, 5, 32, 0), sp(3, "Can 45", ' rot="2700000"', 160, 80, "can"))
        + anchor(px(8, 1, 0, 0, 10, 5, 32, 0), sp(4, "Can 225", ' rot="13500000"', 160, 80, "can"))
        + anchor(px(1, 11, 0, 0, 2, 17, 16, 8), group)
        + anchor(px(4, 11, 0, 0, 4, 17, 60, 8), pic(20, "Picture 90", ' rot="5400000"', 128, 60))
        + anchor(px(6, 12, 0, 0, 8, 15, 0, 0), pic(21, "Picture flipped", ' flipH="1"', 128, 60))
        + anchor(px(9, 13, 0, 0, 11, 15, 0, 0), sp(5, "Arrow 30", ' rot="1800000"', 128, 40, "rightArrow", "DDEBF7"))
        + "</xdr:wsDr>"
    )
    rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    pkg = "http://schemas.openxmlformats.org/package/2006/relationships"
    head = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    parts = {
        "[Content_Types].xml": head
        + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
        '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
        '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
        '<Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/></Types>',
        "_rels/.rels": head
        + f'<Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": head
        + f'<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{R}">'
        '<sheets><sheet name="Sketch" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": head
        + f'<Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": head
        + f'<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{R}">'
        '<sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Turned objects</t></is></c></row>'
        '</sheetData><drawing r:id="rId1"/></worksheet>',
        "xl/worksheets/_rels/sheet1.xml.rels": head
        + f'<Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/drawing" Target="../drawings/drawing1.xml"/></Relationships>',
        "xl/drawings/drawing1.xml": drawing,
        "xl/drawings/_rels/drawing1.xml.rels": head
        + f'<Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/image" Target="../media/image1.png"/></Relationships>',
    }
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in parts.items():
            z.writestr(zipfile.ZipInfo(name, STAMP), text.encode("utf-8"), zipfile.ZIP_DEFLATED)
        z.writestr(zipfile.ZipInfo("xl/media/image1.png", STAMP), png(128, 60), zipfile.ZIP_DEFLATED)
    return buf.getvalue()


def main() -> int:
    lo = sys.argv[1] if len(sys.argv) > 1 else os.path.expanduser("~/.cache/lo/lo.AppImage")
    out_dir = os.path.join(ROOT, "tests", "corpus", "xls")
    scratch = os.path.expanduser("~/.cache/ktmp")
    os.makedirs(scratch, exist_ok=True)
    profile = os.path.join(scratch, "lo-gen-turned")
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        src = os.path.join(tmp, "turned.xlsx")
        with open(src, "wb") as f:
            f.write(xlsx())
        for fmt in ("ods", "xls"):
            made = os.path.join(tmp, f"turned.{fmt}")
            # A new profile makes LibreOffice restart once (exit 81).
            for _ in range(3):
                subprocess.run(
                    [lo, "--headless", f"-env:UserInstallation=file://{profile}", "--convert-to", fmt, "--outdir", tmp, src],
                    capture_output=True,
                )
                if os.path.exists(made):
                    break
            else:
                raise SystemExit(f"LibreOffice didn't write {made}")
            shutil.copy(made, os.path.join(out_dir, f"turned.{fmt}"))
            print(os.path.join(out_dir, f"turned.{fmt}"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
