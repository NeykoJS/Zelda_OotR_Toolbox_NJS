fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // The exe icon needs windres/rc; without them the build goes on (window icon still set at run time).
        if let Err(e) = embed_resource::compile("assets/app.rc", embed_resource::NONE).manifest_optional() {
            println!("cargo:warning=icon resource skipped: {e}");
        }
    }
}
