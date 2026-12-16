//! The non-Git contract is intentionally narrow: one locked Wii std binary,
//! one source file and the selected SDK. Never fingerprint a user's whole folder.
use crate::dol_identity::Tree;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

fn exists(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn file_hash(path: &Path) -> Result<String, String> {
    let fail = |e| format!("{}: {e}", path.display());
    let m = path.symlink_metadata().map_err(fail)?;
    if !m.is_file() || path.canonicalize().map_err(fail)? != path {
        return Err(format!(
            "expected a regular, unlinked input: {}",
            path.display()
        ));
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path).map_err(fail)?, &mut hash).map_err(fail)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn snapshot(app: &Path) -> Result<Tree, String> {
    if exists(&app.join("build.rs"))? || exists(&app.join(".cargo"))? {
        return Err(
            "standalone builds do not support build.rs or local .cargo configuration".into(),
        );
    }
    let mut hasher = Sha256::new();
    hasher.update(b"wii-std-app-v1\0");
    for name in ["Cargo.toml", "Cargo.lock", "src/main.rs"] {
        hasher.update(name.as_bytes());
        hasher.update([0]);
        hasher.update(file_hash(&app.join(name))?.as_bytes());
    }
    let digest = format!("{:x}", hasher.finalize());
    Ok(Tree {
        root: app.into(),
        revision: format!("content-sha256:{digest}"),
        status: String::new(),
        digest,
    })
}

fn tracked_crates(sdk: &Path) -> Result<BTreeSet<PathBuf>, String> {
    let out = Command::new("git")
        .current_dir(sdk)
        .args(["ls-files", "--stage", "-z", "--", "crates"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("cannot enumerate SDK inputs".into());
    }
    let mut files = BTreeSet::new();
    for entry in out.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let (mode, name) = std::str::from_utf8(entry)
            .map_err(|e| e.to_string())?
            .split_once('\t')
            .ok_or("invalid Git index record")?;
        if (mode.starts_with("100644 ") || mode.starts_with("100755 ")) && mode.ends_with(" 0") {
            files.insert(sdk.join(name));
        }
    }
    Ok(files)
}

fn covered(path: &Path, files: &BTreeSet<PathBuf>) -> bool {
    files.contains(path) && path.is_file() && path.canonicalize().is_ok_and(|p| p == path)
}

fn select(app: &Path) -> Result<Option<Tree>, String> {
    for dir in app.ancestors() {
        if exists(&dir.join(".git"))? {
            if dir != app {
                let tracked = Command::new("git")
                    .current_dir(app)
                    .args(["ls-files", "--error-unmatch", "--", "Cargo.toml"])
                    .output()
                    .map_err(|e| e.to_string())?;
                if !tracked.status.success() {
                    return Err("untracked application inside a parent Git repository; use a separate directory or track its manifest".into());
                }
            }
            // A broken or unborn Git checkout must not become a content build.
            let source = Tree::read(app)?;
            if source.root != dir {
                return Err("Git root is not the selected checkout".into());
            }
            return Ok(Some(source));
        }
    }
    Ok(None)
}

pub(super) fn read_app(
    app: &Path,
    sdk: &Path,
    package: &str,
    kind: &str,
    target: &str,
    rustup: &str,
    frozen: bool,
) -> Result<Tree, String> {
    let tree = match select(app)? {
        Some(source) if !frozen => return Ok(source),
        Some(source) => source,
        None => snapshot(app)?,
    };
    let output = Command::new(rustup)
        .current_dir(sdk)
        .args([
            "run",
            "nightly",
            "cargo",
            "metadata",
            "--locked",
            "--offline",
            "--format-version=1",
            "--all-features",
            "--manifest-path",
        ])
        .arg(app.join("Cargo.toml"))
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "verify standalone Cargo.lock and offline dependencies: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let data: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let packages = data["packages"]
        .as_array()
        .ok_or("missing Cargo packages")?;
    let tracked = tracked_crates(sdk)?;
    let app_path = app.join("Cargo.toml");
    let mut found = false;
    for dep in packages {
        if !dep["source"].is_null() {
            if !dep["source"]
                .as_str()
                .is_some_and(|s| s.starts_with("registry+"))
            {
                return Err(
                    "standalone projects require the SDK or a locked registry dependency".into(),
                );
            }
            continue;
        }
        let path = Path::new(
            dep["manifest_path"]
                .as_str()
                .ok_or("missing manifest path")?,
        );
        if path == app_path {
            let targets = dep["targets"].as_array().ok_or("missing Cargo targets")?;
            found = data["workspace_root"].as_str() == app.to_str()
                && data["workspace_members"]
                    .as_array()
                    .is_some_and(|m| m.len() == 1)
                && dep["name"] == package
                && kind == "--bin"
                && targets.len() == 1
                && targets[0]["kind"] == serde_json::json!(["bin"])
                && targets[0]["name"] == target
                && targets[0]["src_path"].as_str() == app.join("src/main.rs").to_str();
        } else if !covered(path, &tracked)
            || dep["targets"]
                .as_array()
                .ok_or("missing SDK targets")?
                .iter()
                .any(|target| target["kind"] == serde_json::json!(["custom-build"]))
        {
            return Err(format!(
                "unidentified local dependency or build script: {}",
                path.display()
            ));
        }
    }
    if !found {
        return Err("standalone application requires an independent, single-bin workspace (src/main.rs, no build scripts)".into());
    }
    Ok(tree)
}

pub(super) fn verify_app(
    tree: &Tree,
    sdk: &Path,
    elf: &Path,
    frozen: bool,
    app: &Path,
) -> Result<(), String> {
    if !tree.revision.starts_with("content-sha256:") {
        tree.verify()?;
        if !frozen {
            return Ok(());
        }
    } else if snapshot(&tree.root)? != *tree || select(&tree.root)?.is_some() {
        return Err("standalone source changed during build".into());
    }
    let file = elf.with_extension("d");
    let depinfo = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    validate_deps(&depinfo, app, sdk)
}

fn validate_deps(line: &str, app: &Path, sdk: &Path) -> Result<(), String> {
    // Cargo's final Makefile dependency line escapes literal spaces. Reject
    // unsupported encodings and additional files rather than hashing them.
    let (_, inputs) = line
        .split_once(": ")
        .ok_or("missing application dependency list")?;
    if inputs.lines().count() != 1 || inputs.contains('\0') {
        return Err("invalid dependency list".into());
    }
    let tracked = tracked_crates(sdk)?;
    let main = app.join("src/main.rs");
    let mut found = false;
    for name in inputs.replace("\\ ", "\0").split_ascii_whitespace() {
        let path = PathBuf::from(name.replace('\0', " "));
        if path == main {
            found = true;
        } else if !covered(&path, &tracked) || path.components().any(|p| p == Component::ParentDir)
        {
            return Err(format!(
                "unsupported standalone input {}; use a Git project for additional sources",
                path.display()
            ));
        }
    }
    if !found {
        return Err("Cargo did not report the selected src/main.rs".into());
    }
    Ok(())
}

#[derive(Serialize, Debug, PartialEq)]
pub(super) struct StdInputs {
    manifest_sha256: String,
    lock_sha256: String,
    target_sha256: String,
    linker_sha256: String,
    sysroot_manifest_sha256: String,
    sysroot: serde_json::Value,
}

pub(super) fn inputs(app: &Path, sdk: &Path, compiler: &Path) -> Result<StdInputs, String> {
    let path = compiler
        .parent()
        .ok_or("missing prepared compiler directory")?
        .join("sysroot/lib/rustlib/powerpc-nintendo-none/wii-std-sysroot.json");
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(StdInputs {
        manifest_sha256: file_hash(&app.join("Cargo.toml"))?,
        lock_sha256: file_hash(&app.join("Cargo.lock"))?,
        target_sha256: file_hash(&sdk.join("targets/powerpc-nintendo-none.json"))?,
        linker_sha256: file_hash(&sdk.join("targets/powerpc-nintendo-none.ld"))?,
        sysroot_manifest_sha256: format!("{:x}", Sha256::digest(&bytes)),
        sysroot: serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_root() -> PathBuf {
        // macOS can return a temporary path through the /var symlink.
        std::env::temp_dir().canonicalize().unwrap()
    }

    #[test]
    fn content_identity_tracks_only_explicit_regular_inputs() {
        crate::dol_build::in_fresh_dir(&test_root(), |dir| {
            fs::create_dir(dir.join("src")).unwrap();
            fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
            fs::write(dir.join("Cargo.toml"), "[workspace]").unwrap();
            assert!(snapshot(dir).is_err(), "missing lock");
            fs::write(dir.join("Cargo.lock"), "lock").unwrap();
            let before = snapshot(dir)?;
            fs::create_dir(dir.join("target")).unwrap();
            fs::write(dir.join("target/log"), "build").unwrap();
            fs::write(dir.join(".env"), "ignored").unwrap();
            assert_eq!(snapshot(dir)?, before);
            for name in ["Cargo.toml", "Cargo.lock", "src/main.rs"] {
                let file = dir.join(name);
                let old = fs::read(&file).unwrap();
                fs::write(&file, "changed").unwrap();
                assert_ne!(snapshot(dir)?.digest, before.digest);
                fs::write(&file, old).unwrap();
            }
            fs::write(dir.join("build.rs"), "fn main() {}").unwrap();
            assert!(snapshot(dir).is_err());
            fs::remove_file(dir.join("build.rs")).unwrap();
            #[cfg(unix)]
            {
                fs::remove_file(dir.join("Cargo.lock")).unwrap();
                std::os::unix::fs::symlink("Cargo.toml", dir.join("Cargo.lock")).unwrap();
                assert!(snapshot(dir).is_err());
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn refuses_undeclared_sources_even_with_spaces() {
        let here = std::env::current_dir().unwrap();
        let sdk = here
            .parent()
            .filter(|_| here.ends_with("xtask"))
            .unwrap_or(&here);
        let app = Path::new("/external demo");
        let line = "out: /external\\ demo/src/main.rs\n";
        assert!(validate_deps(line, app, sdk).is_ok());
        assert!(validate_deps(&format!("{} /other/x", line.trim_end()), app, sdk).is_err());
        assert!(validate_deps("x: /external\\ demo/inc", app, sdk).is_err());
        assert!(
            validate_deps(
                "x: /external\\ demo/src/main.rs /workspace/sdk/crates/../private",
                app,
                sdk
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_untracked_and_linked_sdk_inputs() {
        crate::dol_build::in_fresh_dir(&test_root(), |dir| {
            let sdk = dir.to_path_buf();
            let app = sdk.join("external demo");
            let crates = sdk.join("crates");
            fs::create_dir(&crates).unwrap();
            fs::create_dir(&app).unwrap();
            let tracked = crates.join("tracked.rs");
            let ignored = crates.join("ignored.rs");
            fs::write(&tracked, "// present").unwrap();
            fs::write(&ignored, "// excluded").unwrap();
            fs::write(sdk.join(".gitignore"), "ignored.rs\n").unwrap();
            for args in [&["init", "-q"][..], &["add", "crates/tracked.rs"][..]] {
                assert!(
                    Command::new("git")
                        .current_dir(&sdk)
                        .args(args)
                        .status()
                        .unwrap()
                        .success()
                );
            }
            let deps = |file: &Path| {
                format!(
                    "out: {} {}",
                    app.join("src/main.rs")
                        .display()
                        .to_string()
                        .replace(' ', "\\ "),
                    file.display().to_string().replace(' ', "\\ ")
                )
            };
            validate_deps(&deps(&tracked), &app, &sdk)?;
            assert!(validate_deps(&deps(&ignored), &app, &sdk).is_err());
            assert!(select(&app).is_err(), "unrelated ancestor");
            assert!(select(&sdk).is_err(), "no commit");
            #[cfg(unix)]
            {
                fs::remove_file(&tracked).unwrap();
                std::os::unix::fs::symlink(&ignored, &tracked).unwrap();
                assert!(validate_deps(&deps(&tracked), &app, &sdk).is_err());
            }
            Ok(())
        })
        .unwrap();
    }
}
