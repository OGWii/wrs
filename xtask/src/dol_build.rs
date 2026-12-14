//! External workspaces can have identical Cargo fingerprints and older source
//! timestamps. A private target is required even for a clean Git checkout.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};

pub(super) fn in_fresh_dir<T>(
    base: &Path,
    action: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    fs::create_dir_all(base).map_err(|e| format!("{}: {e}", base.display()))?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = base.join(format!("build-{}-{nonce}", std::process::id()));
    // Only remove directories that this invocation created exclusively.
    fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = action(&dir);
    match fs::remove_dir_all(&dir) {
        Ok(()) => result,
        Err(e) => {
            let cleanup = format!("cannot remove {}: {e}", dir.display());
            Err(match result {
                Ok(_) => cleanup,
                Err(error) => format!("{error}; {cleanup}"),
            })
        }
    }
}

fn build<T>(
    command: &mut Command,
    base: &Path,
    external: bool,
    consume: impl FnOnce(&Path, &[u8]) -> Result<T, String>,
) -> Result<T, String> {
    let run = |dir: &Path| {
        if external {
            command.env("CARGO_BUILD_BUILD_DIR", dir);
        }
        let result = command
            .arg("--target-dir")
            .arg(dir)
            .stderr(std::process::Stdio::inherit())
            .output()
            .map_err(|e| format!("failed to run {command:?}: {e}"))?;
        if !result.status.success() {
            return Err(format!("command {command:?} exited with {}", result.status));
        }
        consume(dir, &result.stdout)
    };
    if external {
        in_fresh_dir(base, run)
    } else {
        run(base)
    }
}

pub(super) fn convert<T>(
    command: &mut Command,
    base: &Path,
    external: bool,
    relative_elf: &Path,
    output: &Path,
    check_inputs: impl FnOnce(&[u8], &Path) -> Result<T, String>,
) -> Result<(PathBuf, T), String> {
    build(command, base, external, |dir, messages| {
        let elf = dir.join(relative_elf);
        let inputs = check_inputs(messages, &elf)?;
        gc_elf::convert_elf_file(&elf, output, gc_elf::DolProfile::Libogc)
            .map_err(|e| e.to_string())?;
        if !external {
            return Ok((elf, inputs));
        }
        // Keep symbols until this output is replaced. Never claim a sibling
        // .elf file in the user's output directory or cache a build per run.
        let destination =
            fs::canonicalize(output).map_err(|e| format!("{}: {e}", output.display()))?;
        let key = Sha256::digest(destination.as_os_str().as_encoded_bytes());
        let symbols = base.join("external-elf");
        fs::create_dir_all(&symbols).map_err(|e| format!("{}: {e}", symbols.display()))?;
        let retained = symbols.join(format!("{key:x}.elf"));
        fs::rename(&elf, &retained)
            .map_err(|e| format!("{} -> {}: {e}", elf.display(), retained.display()))?;
        Ok((retained, inputs))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_projects_with_the_same_package_and_target_build_their_own_bytes() {
        in_fresh_dir(&std::env::temp_dir(), |root| {
            let base = root.join("target");
            let inherited = root.join("shared");
            for marker in ["A", "B"] {
                let app = root.join(marker);
                fs::create_dir_all(app.join("src")).unwrap();
                fs::write(
                    app.join("Cargo.toml"),
                    "[workspace]\n[package]\nname='marker'\nversion='0.1.0'\nedition='2024'\n",
                )
                .unwrap();
                fs::write(
                    app.join("src/main.rs"),
                    format!("fn main() {{ println!(\"{marker}\") }}"),
                )
                .unwrap();
            }
            for marker in ["A", "B", "A"] {
                let mut cmd = Command::new(env!("CARGO"));
                cmd.current_dir(root)
                    .args([
                        "build",
                        "--quiet",
                        "--message-format=json-render-diagnostics",
                        "--offline",
                        "--release",
                        "--manifest-path",
                    ])
                    .arg(root.join(marker).join("Cargo.toml"))
                    .env("CARGO_BUILD_BUILD_DIR", &inherited);
                let scratch = build(&mut cmd, &base, true, |dir, messages| {
                    let records =
                        crate::dol_identity::origins(messages, &root.join(marker), root, "marker")?;
                    assert_eq!(records.len(), 1);
                    let exe = dir
                        .join("release")
                        .join(format!("marker{}", std::env::consts::EXE_SUFFIX));
                    let result = Command::new(exe).output().unwrap();
                    assert!(result.status.success());
                    assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), marker);
                    Ok(dir.to_owned())
                })?;
                assert!(!scratch.exists());
                assert!(!inherited.exists());
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn failed_external_build_cleans_its_directory_only() {
        in_fresh_dir(&std::env::temp_dir(), |base| {
            let other = base.join("other");
            fs::write(&other, b"keep").unwrap();
            let mut cmd = Command::new(base.join("missing"));
            let result = build(&mut cmd, base, true, |_, _| -> Result<(), String> {
                panic!("ran after failure")
            });
            assert!(result.unwrap_err().contains("failed to run"));
            assert_eq!(fs::read_dir(base).unwrap().count(), 1);
            assert_eq!(fs::read(other).unwrap(), b"keep");
            Ok(())
        })
        .unwrap();
    }
}
