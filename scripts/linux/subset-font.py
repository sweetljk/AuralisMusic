"""Rebuild the optional Linux font asset from fonts-noto-cjk 20220127.

Usage: python3 scripts/linux/subset-font.py /path/to/NotoSansCJK-Regular.ttc
Uses fontTools 4.69.1. The resulting asset is checked in for offline builds.
"""
from pathlib import Path
import sys
from fontTools import subset
from fontTools.ttLib import TTFont

font = TTFont(sys.argv[1], fontNumber=2, recalcTimestamp=False)
if font["name"].getDebugName(6) != "NotoSansCJKsc-Regular":
    raise SystemExit("Expected Noto Sans CJK SC Regular at index 2")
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
    label = {1: "Auralis Han", 3: "AuralisHan-Regular", 4: "Auralis Han Regular",
             6: "AuralisHan-Regular"}.get(record.nameID)
    if label:
        record.string = label.encode(record.getEncoding())
cff = font["CFF "].cff
cff.fontNames[0] = "AuralisHan-Regular"
cff[0].FamilyName = "Auralis Han"
cff[0].FullName = "Auralis Han Regular"
out = Path(__file__).resolve().parents[2] / "assets/fonts/AuralisHan-Regular.otf"
font.save(out)
print(out, len(font.getBestCmap()), "code points")
