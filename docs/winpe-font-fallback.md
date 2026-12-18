# Optional WinPE font fallback

The ordinary Windows build still uses the existing system font configuration.
For the single-file x64 WinPE test build, add the Cargo feature `winpe-fonts`
and set `-C target-feature=+crt-static` in the MSVC target Rust flags. This
adds font bytes to NotepadCP.exe; no font install, registration or sidecar is
required. It does not remove ordinary Win32 dependencies.

System UI and mono fonts remain preferred. If usable system fonts are missing,
the feature loads the appropriate proportional or monospaced built-in fallback.
The proportional font covers common simplified and traditional Chinese, basic
and Extension A Han characters that the source font supports, plus punctuation.
It does not claim complete Unicode coverage or all regional Han glyph forms.

## Origin and license

Two modified fonts are included under SIL Open Font License 1.1. They use new
family and PostScript names, keep the original notices, select the static
regular weight, remove hinting, and subset the character set.

- NotepadCP PE Sans is derived from the [Noto Sans SC Google Fonts source](https://github.com/google/fonts/tree/f8656d9819bfc7754f09a597410c58825a5efcfc/ofl/notosanssc).
- NotepadCP PE Mono is derived from the [Noto Sans Mono Google Fonts source](https://github.com/google/fonts/tree/f8656d9819bfc7754f09a597410c58825a5efcfc/ofl/notosansmono).

The exact upstream OFL texts are in [assets/pe-fonts](../assets/pe-fonts) and
are embedded in the single executable. To read them in a console session:

    start "" /b /wait NotepadCP.exe --font-licenses > font-licenses.txt

Use Python with FontTools 4.61.1 to regenerate the subsets. Place the verified
TTFs as notosanssc.ttf and notosansmono.ttf in the input directory:

    python scripts/make-pe-fonts.py upstream-fonts assets/pe-fonts

The script verifies the upstream SHA-256 values and the resulting cmap and
fixed cell width. Do not modify or delete physical machine fonts when testing
this feature: give only the child NotepadCP process an isolated, empty
SystemRoot/Fonts and LOCALAPPDATA font directory, and open a synthetic test file.
