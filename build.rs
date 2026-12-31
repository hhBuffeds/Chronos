/// Gives chronos.exe its icon.
fn main() {
    println!("cargo:rerun-if-changed=assets/chronos.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/chronos.ico")
        .compile()
        .expect("could not add the icon");
}
