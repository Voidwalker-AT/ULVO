use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../docs/branding/ulvo-icon.ico");
    #[cfg(target_os = "windows")]
    {
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let ico_path = manifest_dir.join("..").join("..").join("docs").join("branding").join("ulvo-icon.ico");
        if ico_path.is_file() {
            let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
            let rc_path = out_dir.join("ulvo_app_icon.rc");
            let obj_path = out_dir.join("ulvo_app_icon.o");
            let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
            let rc_content = format!("1 ICON \"{}\"\n", ico_escaped);
            if std::fs::write(&rc_path, rc_content).is_ok() {
                let status = Command::new("windres")
                    .arg(&rc_path)
                    .arg("-O")
                    .arg("coff")
                    .arg("-o")
                    .arg(&obj_path)
                    .status();
                if let Ok(st) = status {
                    if st.success() && obj_path.is_file() {
                        println!("cargo:rustc-link-arg-bins={}", obj_path.display());
                    }
                }
            }
        }
    }
}
