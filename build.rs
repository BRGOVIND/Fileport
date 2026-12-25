use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=fileport.manifest");
    println!("cargo:rerun-if-changed=fileport.rc");
    println!("cargo:rerun-if-changed=assets/fileport.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest =
            PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("fileport.manifest");
        embed_resource::compile_for("fileport.rc", ["fileport"], embed_resource::NONE)
            .manifest_required()
            .expect("Could not embed the Fileport icon");
        println!("cargo:rustc-link-arg-bin=fileport=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=fileport=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
