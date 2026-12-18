use std::path::Path;
use std::{env, fs};

fn main() {
    slint_build::compile("ui/app.slint").expect("the interface files must compile");
    embed_glitch_sound();
}

/// Builds the sound of the glitch into the program when `assets/glitch.mp3`, `.wav` or `.ogg` exists, so that one
/// executable carries everything. The code that plays it asks `GLITCH_SOUND` and does nothing when it is `None`.
fn embed_glitch_sound() {
    let found = ["mp3", "wav", "ogg"]
        .iter()
        .map(|extension| format!("assets/glitch.{extension}"))
        .find(|path| Path::new(path).exists());
    let code = match found {
        Some(path) => format!(
            "pub const GLITCH_SOUND: Option<&[u8]> = Some(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{path}\")));"
        ),
        None => "pub const GLITCH_SOUND: Option<&[u8]> = None;".to_string(),
    };
    let out = Path::new(&env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("glitch_sound.rs");
    fs::write(out, code).expect("the sound file list must be written");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=build.rs");
}
