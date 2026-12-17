"""Build the sample plugin manifest from a locally compiled Wasm host command module."""
import argparse
import json
from pathlib import Path

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('module', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    with args.module.open('rb') as source:
        data = source.read(64 * 1024 + 1)
    if len(data) > 64 * 1024 or not data.startswith(b'\0asm\x01\0\0\0'):
        parser.error('expected WebAssembly binary version 1, at most 64 KiB')
    manifest = {
        'format': 'notepadcp-plugin', 'id': 'sample-wasm', 'name': 'Sample WebAssembly Tools',
        'version': '1.0.0', 'permissions': ['commands'], 'wasm_hex': data.hex(),
        'commands': [{
            'id': 'sample-wasm.upper-ascii', 'name': 'Uppercase ASCII',
            'action': {'op': 'wasm', 'export': 'upper_ascii'},
        }],
    }
    with args.output.open('x', encoding='utf-8') as dest:
        json.dump(manifest, dest, indent=2)
        dest.write('\n')

if __name__ == '__main__':
    main()
