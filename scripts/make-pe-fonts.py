
"""Make static, renamed fonts for the optional NotepadCP WinPE build.
Inputs: official google/fonts Noto Sans SC and Noto Sans Mono variable TTFs.
This modifies glyph coverage and font names, so distribute with both upstream OFL files.
"""
from pathlib import Path
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from hashlib import sha256
import sys

p = Path(sys.argv[1])
pout = Path(sys.argv[2])
pout.mkdir(parents=True, exist_ok=True)
# Keep basic and extended Latin, common symbols, and Chinese punctuation.
COMMON = [(0x20, 0x17F), (0x2000, 0x206F), (0x20A0, 0x20CF),
          (0x2100, 0x22FF), (0x2500, 0x26FF)]
HAN = [(0x3000, 0x303F), (0x3400, 0x4DBF), (0x4E00, 0x9FFF),
       (0xF900, 0xFAFF), (0xFF00, 0xFFEF)]

def convert(stem, expected_input, name, ranges, chars, fixed):
    f = p / f"{stem}.ttf"
    assert sha256(f.read_bytes()).hexdigest() == expected_input
    font = TTFont(f, recalcTimestamp=False)
    axes = {axis.axisTag: axis.defaultValue for axis in font["fvar"].axes}
    axes["wght"] = 400
    options = subset.Options()
    options.hinting = False
    options.name_IDs = list(range(26))
    options.name_languages = ["*"]
    options.layout_features = ["*"]
    s = subset.Subsetter(options=options)
    codepoints = {x for lo, hi in ranges for x in range(lo, hi+1)}
    upstream = set(font.getBestCmap())
    s.populate(unicodes=upstream & codepoints)
    s.subset(font)
    font = instantiateVariableFont(font, axes, inplace=True, optimize=True)
    assert "fvar" not in font
    if "DSIG" in font:
        del font["DSIG"]
    table = font["name"]
    pscript = name.replace(" ", "") + "-Regular"
    replace = {1: name, 2: "Regular", 3: pscript + " 1.0",
               4: name + " Regular", 6: pscript, 16: name, 17: "Regular",
               18: name + " Regular", 21: name, 22: "Regular", 25: pscript}
    rows = [(n.nameID, n.platformID, n.platEncID, n.langID) for n in table.names]
    for i, pf, enc, lang in rows:
        if i in replace:
            table.setName(replace[i], i, pf, enc, lang)
    out = pout / (name.replace(" ", "-") + ".ttf")
    font.recalcTimestamp = False
    font.save(out)
    after = TTFont(out)
    cmap = after.getBestCmap()
    assert all(ord(c) in cmap for c in chars), sorted(c for c in chars if ord(c) not in cmap)
    assert upstream & codepoints <= cmap.keys()
    assert any(n.nameID == 0 for n in after["name"].names)
    if fixed:
        widths = {after["hmtx"].metrics[cmap[ord(c)]][0] for c in "AaWwIil 0123"}
        assert len(widths) == 1, widths
    print(out.name, out.stat().st_size, len(cmap), sha256(out.read_bytes()).hexdigest(), flush=True)

convert("notosanssc", "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da",
        "NotepadCP PE Sans", COMMON+HAN, "中文編輯器測試新建保存取消文件検索复制粘贴《》【】你好．Ｗ", False)
convert("notosansmono", "2cb2adb378a8f574213e23df697050b83c54c27df465a2015552740b2769a081",
        "NotepadCP PE Mono", COMMON, "AaOwAa0123!.=/# +£€\u2190", True)
