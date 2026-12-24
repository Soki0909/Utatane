//! The icon and the name Windows shows for both programs.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("FileDescription", "Utatane").set("ProductName", "Utatane");
    r.compile().expect("rc.exe from the Windows SDK");
}
