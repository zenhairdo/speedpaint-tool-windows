fn main() {
    println!("cargo:rerun-if-changed=assets/speedpaint.ico");

    if cfg!(target_os = "windows") {
        winres::WindowsResource::new()
            .set_icon("assets/speedpaint.ico")
            .compile()
            .expect("failed to embed the Speedpaint application icon");
    }
}
