//! Shared test-only fallback. One owned audit stage/compiler invocation per test
//! process; no package download, dependency install or production invocation.
use std::{path::{Path,PathBuf},sync::OnceLock,fs,process::Command,time::{SystemTime,UNIX_EPOCH}};
use super::reject_links;
pub fn stage()->PathBuf {
    static ROOT:OnceLock<PathBuf>=OnceLock::new();ROOT.get_or_init(||{
        let audit_buf=std::env::var_os("ULVO_PHASE4_AUDIT_ROOT").map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join("ulvo_phase4_gateway_integration")); let audit=audit_buf.as_path();
        reject_links(audit).expect("test audit ancestors cannot be reparses");
        if let Some(root)=std::env::var_os("ULVO_PHASE4_ROOT"){
            let root=PathBuf::from(root);assert!(root.is_absolute());reject_links(&root).unwrap();
            let root=root.canonicalize().unwrap();let audit=audit.canonicalize().unwrap();assert!(root.starts_with(&audit)&&root!=audit);
            let marker=root.join("OWNER");reject_links(&marker).unwrap();assert!(fs::metadata(&marker).unwrap().len()<=256);
            assert!(fs::read_to_string(marker).unwrap().starts_with("ULVO_PHASE4_"));return root;
        }
        fs::create_dir_all(audit).unwrap();
        reject_links(audit).unwrap();
        let root=audit.join(format!("_tests_{}_{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();fs::write(root.join("OWNER"),b"ULVO_PHASE4_SELF_CONTAINED_TEST").unwrap();root
    }).clone()
}
pub fn bytes()->Vec<u8>{
    static BYTES:OnceLock<Vec<u8>>=OnceLock::new();BYTES.get_or_init(||{
        let path=if let Some(path)=std::env::var_os("ULVO_PHASE4_EXECUTABLE"){PathBuf::from(path)}else{
            let root=stage();let source=root.join("fixture-generated.rs");let output=root.join("fixture-generated.exe");
            assert!(!source.exists()&&!output.exists());
            fs::write(&source,r#"fn main(){let args:Vec<_>=std::env::args().skip(1).collect();println!("fixture-runtime-ok args={:?} cwd={}",args,std::env::current_dir().unwrap().display());if args.iter().any(|v|v=="--fail"){eprintln!("fixture-child-exit-17");std::process::exit(17);}}"#).unwrap();
            let repo=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
            let local_rust=repo.join("vault/runtimes/rust/rustup/toolchains/1.96.0-x86_64-pc-windows-gnu/bin/rustc.exe");
            let rust = if local_rust.is_file() { local_rust } else { PathBuf::from("rustc") };
            let local_gcc=repo.join("vault/toolchains/msys2/ucrt64/bin/gcc.exe");
            let mut cmd = Command::new(&rust);
            cmd.arg(&source).args(["-C","debuginfo=0","-C","opt-level=s","-C","panic=abort","-C","strip=symbols","-C","lto"]);
            if local_gcc.is_file() {
                cmd.args(["-C", &format!("linker={}", local_gcc.display())]);
            }
            let result = cmd.arg("-o").arg(&output).output().unwrap();
            fs::write(root.join("fixture-build.stdout"),&result.stdout).unwrap();fs::write(root.join("fixture-build.stderr"),&result.stderr).unwrap();
            assert!(result.status.success(),"managed GNU fixture compilation failed");output
        };
        assert!(fs::metadata(&path).unwrap().len()<=8*1024*1024);fs::read(path).unwrap()
    }).clone()
}
