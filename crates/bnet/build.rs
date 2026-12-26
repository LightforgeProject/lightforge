//! Compiles `lightforge-gamelogin.exe` in when `LIGHTFORGE_GAMELOGIN_EXE`
//! names one, as every package does. `make gamelogin` builds it.

use std::path::PathBuf;

const EXE: &str = "LIGHTFORGE_GAMELOGIN_EXE";

fn main() {
    println!("cargo::rerun-if-env-changed={EXE}");
    println!("cargo::rustc-check-cfg=cfg(gamelogin_built_in)");
    let Some(exe) = std::env::var_os(EXE).filter(|exe| !exe.is_empty()).map(PathBuf::from) else { return };
    // Cargo runs this in the crate's own folder, not where it was called.
    assert!(exe.is_absolute(), "{EXE} has to be a full path, not {}", exe.display());
    assert!(exe.is_file(), "{EXE} names {}, which is not a file", exe.display());
    println!("cargo::rerun-if-changed={}", exe.display());
    println!("cargo::rustc-env={EXE}={}", exe.display());
    println!("cargo::rustc-cfg=gamelogin_built_in");
}
