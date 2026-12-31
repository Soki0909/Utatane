//! The icon and name Windows shows, and the web files sent by the core.
use flate2::{Compression, GzBuilder};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("FileDescription", "Utatane").set("ProductName", "Utatane");
    r.compile().expect("rc.exe from the Windows SDK");

    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for name in ["index.html", "app.js", "panel.js", "keys.js", "sw.js", "manifest.json",
                 "xterm.mjs.gz", "fit.mjs.gz", "xterm.css.gz", "icon-180.png", "icon-192.png", "icon-tab.png", "icon-512.png"] {
        let file = format!("assets/{name}");
        println!("cargo:rerun-if-changed={file}");
        let mut bytes = fs::read(file).unwrap();
        if !name.ends_with(".gz") && !name.ends_with(".png") {
            let mut gz = GzBuilder::new().mtime(0).write(Vec::new(), Compression::best());
            gz.write_all(&bytes).unwrap();
            bytes = gz.finish().unwrap();
            fs::write(out.join(format!("{name}.gz")), &bytes).unwrap();
        }
        fs::write(out.join(format!("{name}.etag")), format!("\"{:x}\"", Sha256::digest(&bytes))).unwrap();
    }
}
