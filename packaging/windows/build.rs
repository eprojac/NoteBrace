//! The build script of both programs, and of the crates that can show dialogs of Windows. Other systems
//! have the icon, the version and the like in the package around the program.

use std::io;

/// The scripts of Cargo and the resource compiler run in folders of their own, so files are named in full.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn main() {
    // Without a line like this, every changed file of the package would run it again.
    println!("cargo:rerun-if-changed={ROOT}/packaging/windows/build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let done = match env!("CARGO_PKG_NAME") {
        "notebrace" => describe("notebrace-app.exe", "NoteBrace"),
        "notebrace-cli" => describe("notebrace.exe", "NoteBrace command line"),
        // The test programs of a crate. Windows does not start one that names functions of its newer
        // controls, as these dialogs do, without the manifest that asks for them.
        _ => with_manifest().compile(),
    };
    if let Err(e) = done {
        println!("cargo:error=the resources for Windows could not be made: {e}");
    }
}

/// What Windows shows about the program `file`, which it calls `description`.
fn describe(file: &str, description: &str) -> io::Result<()> {
    let icon = format!("{ROOT}/assets/app-icon/icon.ico");
    println!("cargo:rerun-if-changed={icon}");
    with_manifest()
        .set_icon(&icon)
        .set("ProductName", "NoteBrace")
        .set("FileDescription", description)
        .set("OriginalFilename", file)
        .set("LegalCopyright", "Copyright (c) 2026 the NoteBrace contributors")
        .compile()
}

fn with_manifest() -> winresource::WindowsResource {
    let manifest = format!("{ROOT}/packaging/windows/notebrace.manifest");
    println!("cargo:rerun-if-changed={manifest}");
    let mut resource = winresource::WindowsResource::new();
    resource.set_manifest_file(&manifest);
    resource
}
