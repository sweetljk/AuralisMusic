"""Rebuild a Linux/macOS font asset from fonts-noto-cjk 20220127.

Usage: python3 scripts/linux/subset-font.py /path/to/NotoSansCJK-Regular.ttc
Pass NotoSansCJK-Bold.ttc to rebuild the matching macOS bold face.
Uses fontTools 4.69.1. Both assets are checked in for offline builds.
"""
from pathlib import Path
import sys
from fontTools import subset
from fontTools.ttLib import TTFont

font = TTFont(sys.argv[1], fontNumber=2, recalcTimestamp=False)
style = {"NotoSansCJKsc-Regular": "Regular", "NotoSansCJKsc-Bold": "Bold"}.get(
    font["name"].getDebugName(6))
if style is None:
    raise SystemExit("Expected Noto Sans CJK SC Regular or Bold at index 2")
postscript = f"AuralisHan-{style}"
full = f"Auralis Han {style}"
options = subset.Options()
options.hinting = False
options.layout_features = []
options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
options.drop_tables += ["GSUB", "GPOS", "GDEF", "BASE", "vhea", "vmtx", "VORG"]
subsetter = subset.Subsetter(options=options)
# Keep mapped CJK characters, kana, Hangul, punctuation and symbols for
# arbitrary song titles and lyrics, not just the current interface strings.
subsetter.populate(unicodes=font.getBestCmap())
subsetter.subset(font)
for record in font["name"].names:
    label = {1: "Auralis Han", 3: postscript, 4: full, 6: postscript}.get(record.nameID)
    if label:
        record.string = label.encode(record.getEncoding())
cff = font["CFF "].cff
cff.fontNames[0] = postscript
cff[0].FamilyName = "Auralis Han"
cff[0].FullName = full
out = Path(__file__).resolve().parents[2] / f"assets/fonts/{postscript}.otf"
font.save(out)
print(out, len(font.getBestCmap()), "code points")
