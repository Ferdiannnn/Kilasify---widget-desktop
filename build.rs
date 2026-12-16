fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=Assets/Kilasify.ico");
    winresource::WindowsResource::new()
        .set("ProductName", "Kilasify")
        .set("FileDescription", "Kilasify - widget desktop Windows")
        .set("OriginalFilename", "Kilasify.exe")
        .set_icon("Assets/Kilasify.ico")
        .set_manifest_file("app.manifest")
        .compile()
}
