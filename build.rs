fn main() {
    let style = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into()).with_edition((1, 19));
    slint_build::compile_with_config("ui/window.slint", style).expect("ui/window.slint");

    println!("cargo:rerun-if-changed=packaging/windows");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut about = winresource::WindowsResource::new();
        about.set_icon("packaging/windows/icon.ico").set_manifest_file("packaging/windows/app.manifest");
        about.set("FileDescription", "PadCuts").set("ProductName", "PadCuts").set("LegalCopyright", "GNU General Public License 3.0"); // the first is its name in Task Manager
        about.compile().expect("packaging/windows");
    }
}
