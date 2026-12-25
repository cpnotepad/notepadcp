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
    "cpnotepad-json-tools":"Format, compact and sort JSON.",
    "cpnotepad-mime-tools":"Encode and decode UTF-8 Base64, URL and quoted-printable text.",
    "cpnotepad-converter":"Convert UTF-8 text and unsigned integers between byte and numeric representations.",
    "cpnotepad-export-tools":"Export selected text to escaped HTML or Unicode RTF in a new document."
}
def manifest(pid,name,items,wasm=None,new=False):
    m={"format":"notepadcp-plugin","id":pid,"name":name,"version":"1.0.0","permissions":["commands"],"commands":[]}
    for key,title,op in items:
        cmd={"id":pid+"."+key,"name":title,"action":{"op":op} if wasm is None else {"op":"wasm","export":op}}
        if new:cmd["output"]="new_document"
        m["commands"].append(cmd)
    if wasm is not None:
        data=wasm.read_bytes();assert data.startswith(b"\0asm\x01\0\0\0") and len(data)<=65536
        m["wasm_hex"]=data.hex()
    path=out/(pid+".json")
    path.write_text(json.dumps(m,indent=2,ensure_ascii=False)+"\n",encoding="utf-8")
    assert path.stat().st_size<=262144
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
        wasm=Path(temp)/(feature+".wasm")
        subprocess.run(common+["--crate-type=cdylib","--crate-name=ncp_"+feature,"--cfg",f'feature="{feature}"',
                               "--extern",f"notepadcp_plugin_sdk={sdk}","-C","link-arg=-zstack-size=65536",
                               "-C","strip=symbols",str(root/"guest.rs"),"-o",str(wasm)],check=True)
        manifest(pid,name,items,wasm,new)
