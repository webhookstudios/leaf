#!/usr/bin/env python3
"""Makes the note fonts from Public Sans (variable): a Regular and a Bold, with no kerning
next to a space. Public Sans tucks a space in tight after a dash, which squeezes the
"- item" lists people write in notes. Needs fontTools. Run from the repo root:
    python3 tools/make-fonts.py
"""
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

SRC = "crates/sedge-kit/assets/PublicSans.ttf"
for weight, name in ((400, "Regular"), (700, "Bold")):
    font = instancer.instantiateVariableFont(TTFont(SRC), {"wght": weight}, static=True)
    cleared = 0
    for lookup in font["GPOS"].table.LookupList.Lookup:
        for sub in lookup.SubTable:
            sub = getattr(sub, "ExtSubTable", sub)
            if not hasattr(sub, "ValueFormat1") or not hasattr(sub, "Coverage"):
                continue
            glyphs = sub.Coverage.glyphs
            if sub.Format == 1:
                for first, pairs in zip(glyphs, sub.PairSet):
                    for pv in pairs.PairValueRecord:
                        if "space" in (first, pv.SecondGlyph) and pv.Value1 and getattr(pv.Value1, "XAdvance", 0):
                            pv.Value1.XAdvance = 0
                            cleared += 1
            elif sub.Format == 2:
                c1 = sub.ClassDef1.classDefs.get("space", 0)
                c2 = sub.ClassDef2.classDefs.get("space", 0)
                for i, rec in enumerate(sub.Class1Record):
                    for j, r2 in enumerate(rec.Class2Record):
                        hit = (i == c1 and "space" in glyphs) or (j == c2 and c2 != 0)
                        if hit and r2.Value1 and getattr(r2.Value1, "XAdvance", 0):
                            r2.Value1.XAdvance = 0
                            cleared += 1
    out = f"crates/sedge-kit/assets/PublicSans-{name}.ttf"
    font.save(out)
    print(f"{out}: {cleared} space kerning pairs cleared")
