fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/netwatchpro.ico");
    #[cfg(windows)]
    {
        // embed-resource 2.x: returns () and aborts the build itself on failure
        embed_resource::compile("assets/app.rc", embed_resource::NONE);
    }
}
