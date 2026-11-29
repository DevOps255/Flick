//! Sharing programs between PCs, the counterpart of the Apps folder on the phone.
//!
//! A program cannot always be copied: many installed programs write to the Windows registry and to folders of the
//! system, so their files alone do not run on another PC. Flick handles the two cases that work:
//!
//! 1. A program that lives in one folder, such as a portable one, is packed into a single zip and sent as a file.
//! 2. The list of the programs installed on this PC is exported with `winget`, sent as a small file, and the other
//!    PC installs the same programs from their official sources with `winget import`. Almost nothing is sent.

use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::process::Command;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// The name of the exported list. The other PC recognises it by its extension, so the name is only for people.
pub const LIST_NAME: &str = "flick-programs.json";

/// Where the files made here wait to be sent.
pub fn work_folder() -> Result<PathBuf> {
    let folder = std::env::temp_dir().join("flick-software");
    std::fs::create_dir_all(&folder).context("cannot create the folder for the software files")?;
    Ok(folder)
}

/// Packs `folder` into `<name of the folder>.zip` inside `into`, and returns the path of the zip.
pub fn pack_folder(folder: &Path, into: &Path) -> Result<PathBuf> {
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .context("this folder has no name")?;
    let target = into.join(format!("{name}.zip"));
    let mut zip = ZipWriter::new(File::create(&target).context("cannot create the zip")?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for entry in WalkDir::new(folder).follow_links(false) {
        let entry = entry?;
        let relative = entry.path().strip_prefix(folder)?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        // A zip always uses forward slashes, and starts at the name of the program, so it unpacks into one folder.
        let inside = Path::new(&name).join(relative);
        let inside = inside.to_string_lossy().replace('\\', "/");
        if entry.file_type().is_dir() {
            zip.add_directory(inside, options)?;
        } else if entry.file_type().is_file() {
            zip.start_file(inside, options)?;
            std::io::copy(&mut File::open(entry.path())?, &mut zip)?;
        }
    }
    zip.finish()?.flush()?;
    Ok(target)
}

/// How many programs a `winget` list holds.
pub fn count_programs(list: &str) -> usize {
    list.matches("\"PackageIdentifier\"").count()
}

/// True when `winget` can be run, which is the case on current Windows 10 and 11.
pub async fn winget_available() -> bool {
    run("winget", &["--version"]).await.is_ok()
}

/// Writes the list of the programs installed on this PC to `into`, and returns the path and the number of programs.
pub async fn export_installed(into: &Path) -> Result<(PathBuf, usize)> {
    let target = into.join(LIST_NAME);
    let path = target.to_string_lossy().to_string();
    run(
        "winget",
        &["export", "-o", &path, "--accept-source-agreements"],
    )
    .await
    .context("winget could not list the programs of this PC")?;
    let text = std::fs::read_to_string(&target).context("winget wrote no list")?;
    Ok((target, count_programs(&text)))
}

/// Installs the programs of a list made by [`export_installed`] on this PC. Returns how many the list holds.
pub async fn install_from_list(list: &Path) -> Result<usize> {
    let text = std::fs::read_to_string(list).context("cannot read the list")?;
    let count = count_programs(&text);
    if count == 0 {
        bail!("this file holds no program");
    }
    let path = list.to_string_lossy().to_string();
    run(
        "winget",
        &[
            "import",
            "-i",
            &path,
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--ignore-unavailable",
        ],
    )
    .await
    .context("winget could not install the programs")?;
    Ok(count)
}

/// Runs a command without a console window, and returns what it printed.
async fn run(program: &str, args: &[&str]) -> Result<String> {
    let mut command = Command::new(program);
    command.args(args).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let output = command
        .output()
        .await
        .with_context(|| format!("cannot run {program}"))?;
    let printed = String::from_utf8_lossy(&output.stdout).to_string();
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let last = printed
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("");
        bail!("{program} stopped: {} {}", error.trim(), last.trim());
    }
    Ok(printed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flick-software-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_packed_folder_unpacks_into_one_folder_with_every_file() {
        let root = scratch("pack");
        let program = root.join("MyTool");
        std::fs::create_dir_all(program.join("plugins")).unwrap();
        std::fs::write(program.join("tool.exe"), b"binary").unwrap();
        std::fs::write(program.join("plugins").join("a.dll"), b"library").unwrap();

        let zip_path = pack_folder(&program, &root).unwrap();
        assert_eq!(zip_path.file_name().unwrap(), "MyTool.zip");

        let mut archive = zip::ZipArchive::new(File::open(zip_path).unwrap()).unwrap();
        let mut names: Vec<String> = archive.file_names().map(String::from).collect();
        names.sort();
        assert!(names.contains(&"MyTool/tool.exe".to_string()));
        assert!(names.contains(&"MyTool/plugins/a.dll".to_string()));

        let mut text = String::new();
        archive
            .by_name("MyTool/plugins/a.dll")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "library");
    }

    #[test]
    fn an_empty_folder_still_packs() {
        let root = scratch("empty");
        let program = root.join("Nothing");
        std::fs::create_dir_all(&program).unwrap();
        assert!(pack_folder(&program, &root).unwrap().exists());
    }

    #[test]
    fn programs_of_a_list_are_counted() {
        let list = r#"{"Sources":[{"Packages":[
            {"PackageIdentifier":"Git.Git"},
            {"PackageIdentifier":"Microsoft.VisualStudioCode"}]}]}"#;
        assert_eq!(count_programs(list), 2);
        assert_eq!(count_programs("{}"), 0);
    }

    #[tokio::test]
    async fn a_missing_program_is_an_error_not_a_crash() {
        assert!(run("flick-no-such-program", &[]).await.is_err());
    }

    #[tokio::test]
    async fn a_list_without_programs_is_refused() {
        let root = scratch("refuse");
        let list = root.join("list.json");
        std::fs::write(&list, "{}").unwrap();
        assert!(install_from_list(&list).await.is_err());
    }
}
