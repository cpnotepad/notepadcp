#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build original candidate plugins (no network, no publication)."""
import json, subprocess,tempfile,os
from pathlib import Path
root=Path(__file__).resolve().parent
out=root/"packages"
out.mkdir(exist_ok=True)
metadata=root/"metadata"
metadata.mkdir(exist_ok=True)
descriptions={
    "cpnotepad-json-tools":"JSON formatting, tree navigation, syntax checks, schemas, data conversion and import.",
    "cpnotepad-mime-tools":"Encode and decode UTF-8 Base64, URL and quoted-printable text.",
    "cpnotepad-converter":"Convert UTF-8 text and unsigned integers between byte and numeric representations.",
    "cpnotepad-export-tools":"Export selected text to escaped HTML or Unicode RTF in a new document."
}
# Real reviewed host commands only; no scripts/URLs from this manifest are executed.
json_extra = [
("docs","Documentation"), ("path-at-caret","Path to current position"),
("select-fragments","Select every valid JSON fragment"), ("check-syntax","Check JSON syntax now"),
("tree","JSON tree viewer"), ("json-from-files","Get JSON from files"), ("json-from-url","Get JSON from a public HTTPS API"),
("sort-arrays","Sort arrays"), ("settings","JSON Tools settings"), ("schema-validate","Validate against JSON Schema"),
("schema-associate","Associate filename with schema"),("schema-infer","Generate schema from JSON"),("schema-sample","Generate a sample from schema"),
("run-tests","Run JSON Tools self-tests"),("about","About JSON Tools"),("error-history","Recent syntax errors"),
("yaml-export","Convert JSON to YAML"),("jsonl-to-json","Parse JSON Lines"),("json-to-jsonl","Array to JSON Lines"),
("quote","Dump text as JSON string(s)"),("unquote","Decode JSON string(s) to text"),("ini-tree","Open tree for INI file"),("regex-results","Regex search to JSON")]
mime_extra = [
("base64-encode-padding","Base64 encode with padding"),("base64-encode-unix","Base64 encode with Unix EOL"),("base64-encode-line","Base64 encode by line"),
("base64-decode-strict","Base64 decode (strict)"),("base64-decode-line","Base64 decode by line"),
("url-encode-line","URL encode RFC 1738 by line"),("url-encode-extended","URL encode extended"),("url-encode-extended-line","URL encode extended by line"),
("url-encode-full","URL encode full"),("url-encode-full-line","URL encode full by line"),("saml-decode","SAML decode")]
extras={
"cpnotepad-json-tools":[(key,title,"host_tool") for key,title in json_extra],
"cpnotepad-mime-tools":[(key,title,"builtin_transform") for key,title in mime_extra]+[("about","About MIME Tools","host_tool")],
"cpnotepad-converter":[(key,title,"host_tool") for key,title in [("panel","Conversion panel"),("edit-config","Edit configuration file"),("about","About Converter")]],
"cpnotepad-export-tools":[(key,title,"host_tool") for key,title in [("save-html","Export to HTML file"),("save-rtf","Export to RTF file"),("copy-html","Copy HTML to clipboard"),("copy-rtf","Copy RTF to clipboard"),("copy-all","Copy all formats to clipboard")]]}
suggestions={"format":"P","minify":"C","path-at-caret":"L","tree":"J","json-from-files":"G","settings":"S"}
# Original 16x16 monochrome toolbar masks, rendered by NotepadCP (not SVG/URLs).
# Paths connect integer pixel centres from top-left. Keep these in the generator
# rather than hand-editing generated packages so the reviewed bytes reproduce.
def toolbar_icon(*strokes):
    rows=[0]*16
    for stroke in strokes:
        for (x0,y0),(x1,y1) in zip(stroke,stroke[1:]):
            dx,dy=abs(x1-x0),-abs(y1-y0)
            sx,sy=1 if x0<x1 else -1,1 if y0<y1 else -1
            err=dx+dy
            while True:
                assert 0<=x0<16 and 0<=y0<16
                rows[y0]|=1<<(15-x0)
                if (x0,y0)==(x1,y1): break
                error=2*err
                if error>=dy: err+=dy; x0+=sx
                if error<=dx: err+=dx; y0+=sy
    return {"light":[f"{row:04X}" for row in rows]}
toolbar_icons={
    ("cpnotepad-json-tools","format"):toolbar_icon(
        [(5,1),(3,1),(2,2),(2,6),(0,7),(2,8),(2,12),(3,14),(5,14)],
        [(10,1),(12,1),(13,2),(13,6),(15,7),(13,8),(13,12),(12,14),(10,14)],
        [(5,4),(10,4)],[(5,7),(9,7)],[(5,10),(10,10)]),
    ("cpnotepad-json-tools","tree"):toolbar_icon(
        [(1,1),(4,1),(4,4),(1,4),(1,1)],[(2,4),(2,12)],
        [(2,6),(7,6)],[(2,12),(7,12)],
        [(7,4),(14,4),(14,8),(7,8),(7,4)],
        [(7,10),(14,10),(14,14),(7,14),(7,10)]),
    ("cpnotepad-mime-tools","base64-encode"):toolbar_icon(
        [(1,3),(14,3),(14,12),(1,12),(1,3)],
        [(1,3),(7,8),(14,3)],[(1,12),(5,8)],[(14,12),(10,8)]),
    ("cpnotepad-converter","panel"):toolbar_icon(
        [(1,4),(14,4)],[(11,1),(14,4),(11,7)],
        [(14,11),(1,11)],[(4,8),(1,11),(4,14)]),
    ("cpnotepad-export-tools","save-html"):toolbar_icon(
        [(1,1),(8,1),(11,4),(11,7)],[(8,1),(8,4),(11,4)],
        [(1,1),(1,14),(8,14)],[(3,5),(6,5)],[(3,8),(6,8)],
        [(7,11),(15,11)],[(12,8),(15,11),(12,14)])
}

def manifest(pid,name,items,wasm=None,new=False):
    m={"format":"notepadcp-plugin","id":pid,"name":name,"version":"1.0.0","permissions":["commands"],"commands":[]}
    if pid == "cpnotepad-json-tools": m["version"]="1.1.0"  # local candidate; never retag published v1.0.0
    for key,title,op in items+extras[pid]:
        action={"op":op} if wasm is None or op in ("host_tool","builtin_transform") else {"op":"wasm","export":op}
        cmd={"id":pid+"."+key,"name":title,"action":action}
        if pid=="cpnotepad-json-tools" and key in suggestions:
            cmd["default_shortcut"]="Ctrl+Alt+Shift+"+suggestions[key]
        if (pid,key) in toolbar_icons: cmd["toolbar"]=toolbar_icons[(pid,key)]
        if new and op!="host_tool":cmd["output"]="new_document"
        m["commands"].append(cmd)
    if wasm is not None:
        data=wasm.read_bytes();assert data.startswith(b"\0asm\x01\0\0\0") and len(data)<=65536
        m["wasm_hex"]=data.hex()
    directory=out if pid == "cpnotepad-json-tools" else root.parent/"crates/plugins/bundled"
    directory.mkdir(exist_ok=True)
    path=directory/(pid+".json")
    path.write_text(json.dumps(m,indent=2,ensure_ascii=False)+"\n",encoding="utf-8")
    assert path.stat().st_size<=262144
    if pid != "cpnotepad-json-tools": return
    sidecar={"schema":1,"id":pid,"sdk":1,"min_app":"0.3.6","max_app_exclusive":None,"platforms":["all"],"description":descriptions[pid],"license":"MIT"}
    (metadata/(pid+".marketplace.json")).write_text(json.dumps(sidecar,indent=2,ensure_ascii=False)+"\n",encoding="utf-8")
    print(path.name,path.stat().st_size)
manifest("cpnotepad-json-tools","JSON Tools",[
    ("format","Format JSON","json_pretty"),("minify","Minify JSON","json_compact"),("sort","Sort JSON keys","json_sort_keys")])
specs=[
    ("mime","cpnotepad-mime-tools","MIME Tools",[
        ("base64-encode","Base64 encode","base64_encode_cmd"),("base64-decode","Base64 decode","base64_decode_cmd"),("url-encode","URL encode","url_encode_cmd"),("url-decode","URL decode","url_decode_cmd"),("qp-encode","Quoted-printable encode","qp_encode_cmd"),("qp-decode","Quoted-printable decode","qp_decode_cmd")],False),
    ("converter","cpnotepad-converter","Text Converter",[
        ("hex-encode","Text to Hex","hex_encode_cmd"),("hex-decode","Hex to Text","hex_decode_cmd"),("dec-hex","Decimal to Hex","dec_hex_cmd"),("hex-dec","Hex to Decimal","hex_dec_cmd"),("dec-bin","Decimal to Binary","dec_bin_cmd"),("bin-dec","Binary to Decimal","bin_dec_cmd"),("dec-oct","Decimal to Octal","dec_oct_cmd"),("oct-dec","Octal to Decimal","oct_dec_cmd")],False),
    ("export","cpnotepad-export-tools","Text Export Tools",[
        ("html","Export to HTML (new tab)","html_cmd"),("rtf","Export to RTF (new tab)","rtf_cmd")],True)]
with tempfile.TemporaryDirectory() as temp:
    sdk=Path(temp)/"libnotepadcp_plugin_sdk.rlib"
    rustc=os.environ.get("RUSTC","rustc")
    common=[rustc,"--edition=2024","--target=wasm32-unknown-unknown","--remap-path-prefix",f"{root.parent}=NotepadCP","-C","panic=abort","-C","opt-level=z"]
    subprocess.run(common+["--crate-type=rlib","--crate-name=notepadcp_plugin_sdk",str(root.parent/"crates/plugin-sdk/src/lib.rs"),"-o",str(sdk)],check=True)
    for feature,pid,name,items,new in specs:
        if feature in ("mime","converter"):
            manifest(pid,name,[(key,title,"builtin_transform") for key,title,_ in items]);continue
        wasm=Path(temp)/(feature+".wasm")
        subprocess.run(common+["--crate-type=cdylib","--crate-name=ncp_"+feature,"--cfg",f'feature="{feature}"',
                               "--extern",f"notepadcp_plugin_sdk={sdk}","-C","link-arg=-zstack-size=65536",
                               "-C","strip=symbols",str(root/"guest.rs"),"-o",str(wasm)],check=True)
        manifest(pid,name,items,wasm,new)
