use sha2::{Digest, Sha256};
use std::env;
use std::fs::File;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Command;

const REFERENCE_MP3: &str = "LIBOGC_MAD_REFERENCE_MP3";
const PROBE_MP3: &str = "LIBOGC_MAD_PROBE_MP3";
const REFERENCE_SHA256: &str = "c1f5d2789060c3e3e1527ebd08c4a7777fb0ca55f4f46da720c919e518b9ae73";

pub(crate) fn run(root: &Path, args: &[String]) -> Result<(), String> {
    match args.split_first() {
        Some((name, rest)) if name == "dolphin-validate" => super::dolphin::preflight(root, rest)?,
        Some((name, [])) if name == "clippy" => clippy()?,
        Some((name, [])) if name == "test-host" => host_tests()?,
        _ => return Err(
            "usage: cargo xtask preflight <clippy|test-host|dolphin-validate> [Dolphin options]"
                .into(),
        ),
    }
    println!(
        "Preflight passed. Run cargo xtask {} with the same environment.",
        args.join(" ")
    );
    Ok(())
}

fn fixture(variable: &str, expected: Option<&str>) -> Result<(), String> {
    let path = env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| {
            format!("set {variable} to an absolute fixture path; see docs/dependencies.md")
        })?;
    check_fixture(&path, expected).map_err(|error| format!("{variable}: {error}"))
}

fn check_fixture(path: &Path, expected: Option<&str>) -> Result<(), String> {
    let mut file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!("{} must be a nonempty file", path.display()));
    }
    if let Some(expected) = expected {
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let observed = format!("{:x}", hash.finalize());
        if observed != expected {
            return Err(format!(
                "{} has SHA-256 {observed}; expected {expected}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn nightly() -> Result<String, String> {
    let rustup = env::var("RUSTUP").unwrap_or_else(|_| "rustup".into());
    let rustc = super::rustup_which(&rustup, "rustc")?;
    super::rustup_which(&rustup, "cargo")?;
    let rust_src = Path::new(&rustc)
        .ancestors()
        .nth(2)
        .map(|path| path.join("lib/rustlib/src/rust/library/core/Cargo.toml"));
    if !rust_src.is_some_and(|path| path.is_file()) {
        return Err(
            "nightly rust-src is missing; run rustup component add rust-src --toolchain nightly"
                .into(),
        );
    }
    Ok(rustup)
}

fn command_ok(command: &mut Command) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("{command:?}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} exited with {status}"))
    }
}

pub(crate) fn clippy() -> Result<(), String> {
    fixture(REFERENCE_MP3, Some(REFERENCE_SHA256))?;
    fixture(PROBE_MP3, None)?;
    super::rustup_which(&nightly()?, "cargo-clippy")?;
    command_ok(Command::new("cargo").args(["clippy", "--version"]))
}

pub(crate) fn host_tests() -> Result<(), String> {
    fixture(REFERENCE_MP3, Some(REFERENCE_SHA256))?;
    command_ok(Command::new("rustc").arg("--version"))?;
    command_ok(Command::new("python3").arg("--version"))?;
    loopback()
}

pub(crate) fn dolphin_build<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    for name in names {
        match name {
            "mp3player_probe" | "mad_decode_probe" => fixture(PROBE_MP3, None)?,
            "libmad_rs_decode_probe" => fixture(REFERENCE_MP3, Some(REFERENCE_SHA256))?,
            _ => {}
        }
    }
    nightly().map(|_| ())
}

pub(crate) fn loopback() -> Result<(), String> {
    let address = (Ipv4Addr::LOCALHOST, 0);
    let result = TcpListener::bind(address).and_then(|_| UdpSocket::bind(address));
    result.map(|_| ()).map_err(|error| format!("cannot bind local test sockets: {error}; run the check in an environment with loopback socket access"))
}

pub(crate) fn artifact_space(path: &Path) -> Result<(), String> {
    let absolute = std::path::absolute(path).map_err(|error| error.to_string())?;
    let existing = absolute
        .ancestors()
        .find(|parent| parent.exists())
        .ok_or_else(|| format!("no existing parent for {}", path.display()))?;
    let output = Command::new("df")
        .arg("-Pk")
        .arg(existing)
        .output()
        .map_err(|error| format!("cannot check space at {}: {error}", existing.display()))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let available_kib = text
        .lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|_| output.status.success())
        .ok_or_else(|| format!("cannot read available space at {}", existing.display()))?;
    if available_kib == 0 {
        return Err(format!("no available space at {}", existing.display()));
    }
    println!(
        "Artifact filesystem has {available_kib} KiB available at {}",
        existing.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_requires_an_existing_file_with_the_expected_digest() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let expected = format!("{:x}", Sha256::digest(std::fs::read(&manifest).unwrap()));
        assert!(check_fixture(&manifest, Some(&expected)).is_ok());
        assert!(
            check_fixture(&manifest, Some(REFERENCE_SHA256))
                .unwrap_err()
                .contains("expected")
        );
        assert!(check_fixture(&manifest.join("missing"), None).is_err());
    }
}
