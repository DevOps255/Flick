//! The hand models, downloaded once and kept in the cache folder of the user.
//!
//! They are Google's MediaPipe palm detector and hand landmark models in ONNX form, under the Apache 2.0 licence,
//! a few megabytes each. They are not stored in the repository: the first start with a camera fetches them.
//! A SHA-256 is written next to each file after the download, and checked at every later start, so a file that
//! was cut or changed on the disk is fetched again instead of being loaded.

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const PALM: &str = "palm_detection.onnx";
pub const LANDMARKS: &str = "hand_landmark_lite.onnx";

const SOURCE: &str = "https://huggingface.co/michele-xilo/blazepose-rs/resolve/main/";
/// A model smaller than this is an error page, not a model.
const MIN_BYTES: u64 = 100 * 1024;

pub fn folder() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("flick")
        .join("models")
}

fn hash_of(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn hash_file(model: &Path) -> PathBuf {
    let mut name = model.as_os_str().to_owned();
    name.push(".sha256");
    PathBuf::from(name)
}

/// True when the model is on the disk and still matches the hash written at the download.
fn is_intact(model: &Path) -> bool {
    let Ok(expected) = std::fs::read_to_string(hash_file(model)) else {
        return false;
    };
    std::fs::metadata(model).is_ok_and(|m| m.len() >= MIN_BYTES)
        && hash_of(model).is_ok_and(|actual| actual == expected.trim())
}

fn download(name: &str, folder: &Path) -> Result<()> {
    let target = folder.join(name);
    let partial = folder.join(format!("{name}.part"));
    let response = ureq::get(&format!("{SOURCE}{name}"))
        .call()
        .with_context(|| format!("cannot download {name}"))?;
    let mut file = std::fs::File::create(&partial)?;
    let copied = std::io::copy(&mut response.into_reader(), &mut file)?;
    file.flush()?;
    drop(file);
    if copied < MIN_BYTES {
        let _ = std::fs::remove_file(&partial);
        bail!("the download of {name} stopped after {copied} bytes");
    }
    std::fs::rename(&partial, &target)?;
    std::fs::write(hash_file(&target), hash_of(&target)?)?;
    Ok(())
}

/// Makes sure both models are on the disk and returns their folder. `say` receives what is being done,
/// for the screen.
pub fn ensure(say: impl Fn(&str)) -> Result<PathBuf> {
    let folder = folder();
    std::fs::create_dir_all(&folder).context("cannot create the models folder")?;
    for name in [PALM, LANDMARKS] {
        if !is_intact(&folder.join(name)) {
            say("Downloading the hand models, once");
            download(name, &folder)?;
        }
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flick-models-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_with_its_hash_is_intact() {
        let dir = scratch("intact");
        let model = dir.join("m.onnx");
        std::fs::write(&model, vec![7u8; 200 * 1024]).unwrap();
        std::fs::write(hash_file(&model), hash_of(&model).unwrap()).unwrap();
        assert!(is_intact(&model));
    }

    #[test]
    fn a_changed_file_is_not_intact() {
        let dir = scratch("changed");
        let model = dir.join("m.onnx");
        std::fs::write(&model, vec![7u8; 200 * 1024]).unwrap();
        std::fs::write(hash_file(&model), hash_of(&model).unwrap()).unwrap();
        std::fs::write(&model, vec![8u8; 200 * 1024]).unwrap();
        assert!(!is_intact(&model));
    }

    #[test]
    fn a_file_without_a_hash_is_not_intact() {
        let dir = scratch("nohash");
        let model = dir.join("m.onnx");
        std::fs::write(&model, vec![7u8; 200 * 1024]).unwrap();
        assert!(!is_intact(&model));
    }

    #[test]
    fn a_tiny_file_is_not_a_model() {
        let dir = scratch("tiny");
        let model = dir.join("m.onnx");
        std::fs::write(&model, b"<html>error</html>").unwrap();
        std::fs::write(hash_file(&model), hash_of(&model).unwrap()).unwrap();
        assert!(!is_intact(&model));
    }
}
