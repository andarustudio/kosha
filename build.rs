use std::env;
use std::path::{Path, PathBuf};

fn find_windres() -> Option<PathBuf> {
    let candidates = ["windres.exe", "x86_64-w64-mingw32-windres.exe"];
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            for name in &candidates {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    if let Ok(profile) = env::var("USERPROFILE") {
        let mingw_bin = Path::new(&profile)
            .join(".rustup")
            .join("toolchains")
            .join("stable-x86_64-pc-windows-gnu")
            .join("lib")
            .join("rustlib")
            .join("x86_64-pc-windows-gnu")
            .join("bin");
        for name in &candidates {
            let p = mingw_bin.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    None
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/app-icon.png");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = match env::var("OUT_DIR") {
        Ok(v) => PathBuf::from(v),
        Err(_) => return,
    };
    let ico_path = out_dir.join("app.ico");

    if let Ok(img) = image::open("assets/app-icon.png") {
        let resized = img.resize_exact(64, 64, image::imageops::FilterType::Lanczos3);
        let _ = resized.save_with_format(&ico_path, image::ImageFormat::Ico);
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let windres_path = find_windres();

    if target_env == "gnu" && windres_path.is_none() {
        println!("cargo:warning=windres not found; skipping Windows resource embedding");
        return;
    }

    let mut res = winresource::WindowsResource::new();
    if let Some(wr) = windres_path {
        if let Some(s) = wr.to_str() {
            res.set_windres_path(s);
        }
    }
    if ico_path.is_file() {
        if let Some(s) = ico_path.to_str() {
            res.set_icon(s);
        }
    }
    let ver = env!("CARGO_PKG_VERSION");
    let orig_name = format!("Kosha v{ver}.exe");
    res.set("ProductName", "Kosha - Multiple Clipboard");
    res.set("FileDescription", "Kosha - Multiple Clipboard by AndaruStudio");
    res.set("CompanyName", "AndaruStudio");
    res.set("OriginalFilename", &orig_name);
    res.set("LegalCopyright", "(c) AndaruStudio");

    if let Err(err) = res.compile() {
        println!("cargo:warning=Failed to compile Windows resources: {err}");
    }
}
