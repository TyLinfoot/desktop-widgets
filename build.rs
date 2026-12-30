//! Embeds the icon, version info and manifest into the executable.

fn main() {
    println!("cargo:rerun-if-changed=assets");
    embed_resource::compile_for("assets/app.rc", ["DesktopWidgets"], embed_resource::NONE)
        .manifest_required()
        .expect("resource compiler (part of the Windows SDK) is required");
}
