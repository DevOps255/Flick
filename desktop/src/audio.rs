//! The sound of the glitch that plays with the Save name button of the profile.
//!
//! The sound file is `assets/glitch.mp3`, `.wav` or `.ogg`, built into the program by `build.rs`. Without that file
//! `GLITCH_SOUND` is `None` and nothing plays. The sound runs on its own thread, so the interface never waits for it.

use rodio::{Decoder, OutputStream, Sink};
use std::io::Cursor;

include!(concat!(env!("OUT_DIR"), "/glitch_sound.rs"));

/// Plays the sound once, if the program holds one. A PC without a sound device plays nothing and says nothing.
pub fn play_glitch() {
    let Some(bytes) = GLITCH_SOUND else { return };
    std::thread::spawn(move || {
        let Ok((_stream, handle)) = OutputStream::try_default() else {
            return;
        };
        let Ok(sink) = Sink::try_new(&handle) else {
            return;
        };
        let Ok(source) = Decoder::new(Cursor::new(bytes)) else {
            return;
        };
        sink.append(source);
        sink.sleep_until_end();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playing_without_a_sound_or_a_device_does_not_fail() {
        play_glitch();
    }
}
