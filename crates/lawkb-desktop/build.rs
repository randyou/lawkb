//! Windows debug GPUI renders substantial widget trees on the native thread.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=lawkb.rc");
        println!("cargo:rerun-if-changed=../../assets/brand/lawkb.ico");
        embed_resource::compile_for("lawkb.rc", ["lawkb-desktop"], embed_resource::NONE)
            .manifest_required()
            .expect("embed the LawKB desktop icon");
    }
    // Windows CI hit STATUS_STACK_OVERFLOW with the default 2 MiB PE reserve.
    // Reserve 16 MiB of virtual address space; the loader commits pages on use.
    // This affects only the native desktop binary, not workers or libraries.
    let flag = match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => "/STACK:16777216",
        Ok("gnu") => "-Wl,--stack,16777216",
        _ => return,
    };
    println!("cargo:rustc-link-arg-bin=lawkb-desktop={flag}");
}
