//! Embeds the application icon into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/sharktools.ico");
    // Only when building on Windows itself: the resource compiler lives there.
    if cfg!(windows) && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icons/sharktools.ico");
        resource.compile().expect("no se pudo incrustar el icono");
    }
}
