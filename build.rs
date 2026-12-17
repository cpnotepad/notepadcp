use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut assets = String::from("pub const ICONS:&[(&str,[&[u8];4])]=&[\n");
    let mut names: Vec<_> = fs::read_dir("assets/classic")
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|v| v == "png"))
        .collect();
    names.sort();
    for p in names {
        let stem = p.file_stem().unwrap().to_str().unwrap();
        assert!(stem.chars().all(|c| c == '-' || c.is_ascii_alphanumeric()));
        assets += &format!("(\"{stem}\",[");
        for dir in ["classic", "modern", "modern-light", "classic-dark"] {
            assets += &format!(
                "include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"),\"/assets/{dir}/{stem}.png\")),"
            );
        }
        assets += "]),\n";
    }
    assets += "];\n";
    fs::write(out.join("icons.rs"), assets).unwrap();
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/NotepadCP.ico")
            .set_manifest_file("assets/windows.manifest")
            .set("OriginalFilename", "NotepadCP.exe")
            .set("ProductName", "NotepadCP")
            .set("FileDescription", "NotepadCP Text Editor")
            .set(
                "LegalCopyright",
                "Copyright (C) 2026 NotepadCP contributors",
            )
            .set("CompanyName", "NotepadCP");
        resource
            .compile()
            .expect("embed NotepadCP Windows resources");
    }
    #[cfg(not(windows))]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let res = out.join("app.rc");
        let object = out.join("app-res.o");
        let version = env!("CARGO_PKG_VERSION");
        let tuple = format!(
            "{},{},{},0",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH")
        );
        fs::write(
            &res,
            include_str!("assets/windows.rc")
                .replace("@VERSION_TUPLE@", &tuple)
                .replace("@VERSION@", version),
        )
        .unwrap();
        let mut rc = std::process::Command::new("x86_64-w64-mingw32-windres");
        if let Ok(cc) = env::var("CC_x86_64_pc_windows_gnu") {
            rc.arg(format!("--preprocessor={cc}"))
                .arg("--preprocessor-arg=-E")
                .arg("--preprocessor-arg=-xc");
        }
        let status = rc.arg(&res).arg(&object).status().unwrap();
        assert!(status.success());
        println!("cargo:rustc-link-arg={}", object.display());
    }
}
