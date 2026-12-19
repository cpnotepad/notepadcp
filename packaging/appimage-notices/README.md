# AppImage host runtime

The Linux AppImage embeds the unmodified upstream `runtime-x86_64`
from [type2-runtime release 20251108](https://github.com/AppImage/type2-runtime/releases/tag/20251108).
The matching [runtime source and build inputs](https://github.com/AppImage/type2-runtime/tree/dd6cebedcbddde9c82f89b011e8e1d40b6e43868)
include the build recipe and patches. The upstream MIT license accompanies this
notice. The upstream binary also statically links dependencies; their
respective notices and source/relinking requirements remain separate from
NotepadCP's license. Verify those requirements and corresponding sources
before distributing the AppImage publicly. `appimagetool` builds the
container but is not shipped in it.
