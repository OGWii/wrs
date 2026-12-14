#![cfg_attr(target_arch = "powerpc", feature(restricted_std))]

#[cfg(target_arch = "powerpc")]
extern crate ogc_std_runtime;

use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;

fn worker_message(mut input: Vec<u8>) -> io::Result<Vec<u8>> {
    let mailbox = Arc::new(Mutex::new(None));
    let sender = Arc::clone(&mailbox);
    let worker = thread::Builder::new().spawn(move || {
        input.make_ascii_uppercase();
        let mut slot = sender.lock().map_err(|_| io::Error::other("send lock"))?;
        *slot = Some(input);
        Ok::<_, io::Error>(())
    })?;
    worker
        .join()
        .map_err(|_| io::Error::other("worker panicked"))??;
    mailbox
        .lock()
        .map_err(|_| io::Error::other("receive lock"))?
        .take()
        .ok_or_else(|| io::Error::other("empty mailbox"))
}

#[cfg(any(test, all(feature = "sd", target_arch = "powerpc")))]
fn verify_file(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    use std::fs::{self, File};
    // Acquire ownership first. A collision must not overwrite or remove a file.
    let mut file = File::create_new(path)?;
    let check = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if fs::read(path)? != bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "reopened bytes differ",
            ));
        }
        Ok(())
    })();
    finish(check, fs::remove_file(path))
}

#[cfg(any(test, all(feature = "sd", target_arch = "powerpc")))]
fn finish(check: io::Result<()>, cleanup: io::Result<()>) -> io::Result<()> {
    match (check, cleanup) {
        (Err(error), Err(cleanup)) => Err(io::Error::new(
            error.kind(),
            format!("{error}; cleanup: {cleanup}"),
        )),
        (result, Ok(())) | (Ok(()), result) => result,
    }
}

#[cfg(all(feature = "sd", target_arch = "powerpc"))]
fn verify_sd(bytes: &[u8]) -> io::Result<()> {
    ogc_fat::mount_sd().map_err(|err| io::Error::other(format!("mount sd: {err:?}")))?;
    let check = verify_file(std::path::Path::new("sd:/hello-wii.tmp"), bytes);
    finish(
        check,
        ogc_fat::unmount(c"sd").map_err(|err| io::Error::other(format!("unmount sd: {err:?}"))),
    )
}

fn run() -> io::Result<()> {
    let message = worker_message(b"Hello, Wii!".to_vec())?;
    if message != b"HELLO, WII!" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "wrong worker message",
        ));
    }
    writeln!(
        io::stdout(),
        "Worker joined: {}",
        String::from_utf8_lossy(&message)
    )?;
    #[cfg(all(feature = "sd", target_arch = "powerpc"))]
    {
        verify_sd(&message)?;
        writeln!(
            io::stdout(),
            "SD: {} bytes match. File removed. Volume unmounted.",
            message.len()
        )?;
    }
    #[cfg(not(all(feature = "sd", target_arch = "powerpc")))]
    writeln!(io::stdout(), "SD: not selected.")?;
    io::stdout().flush()
}

fn main() -> ExitCode {
    #[cfg(target_arch = "powerpc")]
    {
        ogc_video::init();
        // SAFETY: null selects the SDK's default console before workers start.
        if unsafe { ogc_video::console_init(std::ptr::null_mut()) }.is_null() {
            return ExitCode::FAILURE;
        }
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hello-wii: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn worker_publishes_the_transformed_buffer() {
        for (input, expected) in [(&b"aZ!\0\xff"[..], &b"AZ!\0\xff"[..]), (b"", b"")] {
            assert_eq!(worker_message(input.to_vec()).unwrap(), expected);
        }
    }

    #[test]
    fn file_round_trip_and_collision() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("hello-wii-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("owned.tmp");
        verify_file(&path, b"a\x00b\xff")?;
        assert!(!path.try_exists()?);
        fs::write(&path, b"retain")?;
        assert_eq!(
            verify_file(&path, b"replacement").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path)?, b"retain");
        fs::remove_file(&path)?;
        fs::remove_dir(dir)
    }

    #[test]
    fn cleanup_cannot_mask_failure() {
        let fail = || Err(io::Error::other("failed check"));
        let cleanup = || Err(io::Error::other("failed cleanup"));
        assert!(finish(fail(), Ok(())).is_err());
        assert!(finish(Ok(()), cleanup()).is_err());
        let err = finish(fail(), cleanup()).unwrap_err().to_string();
        assert!(err.contains("failed check") && err.contains("failed cleanup"));
    }
}
