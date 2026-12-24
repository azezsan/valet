//! Puts Valet's icon in `valet.exe`. It does nothing for any other target
//! than Windows.

fn main() {
    println!("cargo:rerun-if-changed=assets/valet.rc");
    println!("cargo:rerun-if-changed=assets/valet.ico");
    // The icon is named from the folder it is in.
    let folder = embed_resource::ParamsIncludeDirs(["assets"]);
    embed_resource::compile("assets/valet.rc", folder)
        .manifest_optional()
        .expect("the icon goes into valet.exe");
}
