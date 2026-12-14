//! Record the inputs of this build, not the state of a nearby checkout later.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, PartialEq, Eq, Clone)]
pub(super) struct Tree {
    pub root: PathBuf,
    pub revision: String,
    pub status: String,
    pub digest: String,
}

fn hash_field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
}

impl Tree {
    pub fn read(source: &Path) -> Result<Self, String> {
        let git = |dir: &Path, args: &[&str]| -> Result<Vec<u8>, String> {
            let result = Command::new("git")
                .env("GIT_OPTIONAL_LOCKS", "0")
                .current_dir(dir)
                .args(args)
                .output()
                .map_err(|e| e.to_string())?;
            if !result.status.success() {
                return Err(format!(
                    "git {args:?} in {}: {}",
                    dir.display(),
                    String::from_utf8_lossy(&result.stderr)
                ));
            }
            Ok(result.stdout)
        };
        let root = PathBuf::from(
            String::from_utf8(git(source, &["rev-parse", "--show-toplevel"])?)
                .map_err(|e| e.to_string())?
                .trim_end_matches('\n'),
        )
        .canonicalize()
        .map_err(|e| e.to_string())?;
        let revision = String::from_utf8(git(&root, &["rev-parse", "HEAD"])?)
            .map_err(|e| e.to_string())?
            .trim()
            .to_owned();
        let status = String::from_utf8(git(&root, &["status", "--short"])?)
            .map_err(|e| e.to_string())?
            .trim()
            .to_owned();
        let mut hash = Sha256::new();
        // The index carries the staged blob IDs, file modes, and stage numbers.
        hash_field(&mut hash, &git(&root, &["ls-files", "--stage", "-z"])?);
        let files = git(
            &root,
            &[
                "ls-files",
                "--modified",
                "--others",
                "--exclude-standard",
                "-z",
            ],
        )?;
        let names = files
            .split(|b| *b == 0)
            .filter(|v| !v.is_empty())
            .collect::<BTreeSet<_>>();
        for name in names {
            let path = root.join(std::str::from_utf8(name).map_err(|e| e.to_string())?);
            let fail = |e: std::io::Error| format!("{}: {e}", path.display());
            hash_field(&mut hash, name);
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    hash_field(&mut hash, b"deleted")
                }
                Err(e) => return Err(fail(e)),
                Ok(meta) if meta.is_symlink() => {
                    hash_field(&mut hash, b"link");
                    hash_field(
                        &mut hash,
                        fs::read_link(&path)
                            .map_err(fail)?
                            .as_os_str()
                            .as_encoded_bytes(),
                    );
                }
                Ok(meta) if meta.is_file() => {
                    hash_field(&mut hash, b"file");
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        hash_field(
                            &mut hash,
                            &(meta.permissions().mode() & 0o111).to_be_bytes(),
                        );
                    }
                    let mut content = Sha256::new();
                    std::io::copy(&mut fs::File::open(&path).map_err(fail)?, &mut content)
                        .map_err(fail)?;
                    hash_field(&mut hash, &content.finalize());
                }
                Ok(_) => return Err(format!("cannot identify non-file input {}", path.display())),
            }
        }
        Ok(Self {
            root,
            revision,
            status,
            digest: format!("{:x}", hash.finalize()),
        })
    }

    pub fn verify(&self) -> Result<(), String> {
        if Self::read(&self.root)? != *self {
            return Err(format!(
                "source changed during build: {}",
                self.root.display()
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Origin {
    manifest_path: PathBuf,
    target: CargoTarget,
    features: Vec<String>,
}

#[derive(Debug, Ord, PartialOrd, Eq, PartialEq, Serialize, Deserialize)]
struct CargoTarget {
    name: String,
}

// Compiler artifacts include freshly compiled and cached dependencies. A
// separate metadata invocation can include packages that were never built.
pub(super) fn origins(
    messages: &[u8],
    app: &Path,
    sdk: &Path,
    package: &str,
) -> Result<BTreeSet<Origin>, String> {
    let mut found = BTreeSet::new();
    let mut app_found = false;
    let mut sdk_found = false;
    for line in messages
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
    {
        let message: serde_json::Value =
            serde_json::from_slice(line).map_err(|e| format!("Cargo message: {e}"))?;
        if message["reason"] != "compiler-artifact" {
            continue;
        }
        let mut item: Origin =
            serde_json::from_value(message).map_err(|e| format!("Cargo artifact: {e}"))?;
        item.manifest_path = item
            .manifest_path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", item.manifest_path.display()))?;
        if package == "hbc-rs" {
            let name = item.target.name.as_str();
            if item.manifest_path == app.join("Cargo.toml") && matches!(name, "hbc-rs" | "hbc_rs") {
                app_found = true;
            }
            if name.starts_with("ogc_")
                || matches!(
                    name,
                    "wpad_sys" | "libdb_sys" | "gdb_transport" | "wiiuse_rs"
                )
            {
                if !item.manifest_path.starts_with(sdk.join("crates")) {
                    return Err(format!(
                        "wrong SDK for {name}: {}",
                        item.manifest_path.display()
                    ));
                }
                sdk_found |= name == "ogc_core";
            }
        }
        found.insert(item);
    }
    if found.is_empty() || (package == "hbc-rs" && !(app_found && sdk_found)) {
        return Err("missing Cargo source or SDK artifacts".into());
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_changes_for_untracked_staged_and_unstaged_bytes() {
        crate::dol_build::in_fresh_dir(&std::env::temp_dir(), |dir| {
            let run = |args: &[&str]| {
                let result = Command::new("git")
                    .current_dir(dir)
                    .args(args)
                    .output()
                    .unwrap();
                assert!(result.status.success(), "{:?}", result.stderr);
            };
            run(&["init", "--quiet"]);
            let path = dir.join("source file.rs");
            fs::write(&path, "base").unwrap();
            run(&["add", "."]);
            run(&[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--quiet",
                "--no-gpg-sign",
                "-m",
                "fixture",
            ]);
            let snapshot = || Tree::read(dir).unwrap();
            let clean = snapshot();
            assert_eq!(clean, snapshot());
            fs::write(&path, "edit-a").unwrap();
            let a = snapshot();
            fs::write(&path, "edit-b").unwrap();
            let b = snapshot();
            assert_eq!(a.status, b.status);
            assert_ne!(a.digest, b.digest);
            run(&["add", "."]);
            let staged = snapshot();
            assert_ne!(staged.digest, b.digest);
            let other = dir.join("another file.rs");
            fs::write(&other, "one").unwrap();
            let added = snapshot();
            fs::write(&other, "two").unwrap();
            assert_ne!(added.digest, snapshot().digest);
            assert_ne!(staged.digest, added.digest);
            assert!(clean.verify().is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn rejects_a_matching_crate_from_a_different_checkout() {
        crate::dol_build::in_fresh_dir(&std::env::temp_dir(), |dir| {
            let dir = dir.canonicalize().unwrap();
            let app = dir.join("hbc-rs");
            let sdk = dir.join("libogc-rs");
            let write = |tree: &Path, name: &str| {
                fs::create_dir_all(tree).unwrap();
                let path = tree.join("Cargo.toml");
                fs::write(&path, "").unwrap();
                serde_json::json!({"reason":"compiler-artifact","manifest_path":path,
                    "package_id":name,"target":{"name":name},"features":[]})
                .to_string()
            };
            let app_msg = write(&app, "hbc-rs");
            let dep_msg = write(&sdk.join("crates/ogc-core"), "ogc_core");
            let wrong_msg = write(&dir.join("other/crates/ogc-core"), "ogc_core");
            let read = |msgs: String| origins(msgs.as_bytes(), &app, &sdk, "hbc-rs");
            assert_eq!(read(format!("{app_msg}\n{dep_msg}")).unwrap().len(), 2);
            assert!(read(format!("{app_msg}\n{dep_msg}\n{wrong_msg}")).is_err());
            assert!(read(app_msg).is_err());
            assert!(read(dep_msg).is_err());
            Ok(())
        })
        .unwrap();
    }
}
