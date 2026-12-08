//! Read a raw GameCube disc header from one or more files, supplied in order.

use std::{
    env,
    ffi::OsStr,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    process::ExitCode,
};

use ogc_game_image::{GameCubeHeader, ReadAt, ReadError, SplitImage};

struct HostFile {
    file: File,
    len: u64,
}

impl HostFile {
    fn open(path: &OsStr) -> io::Result<Self> {
        let file = File::open(Path::new(path))?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        Ok(Self {
            file,
            len: metadata.len(),
        })
    }
}

impl ReadAt for HostFile {
    type Error = io::Error;

    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, output: &mut [u8]) -> Result<usize, ReadError<Self::Error>> {
        if offset >= self.len || output.is_empty() {
            return Ok(0);
        }
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(ReadError::Source)?;
        loop {
            match self.file.read(output) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                result => return result.map_err(ReadError::Source),
            }
        }
    }
}

fn inspect() -> Result<(), String> {
    let mut segments: Vec<_> = env::args_os()
        .skip(1)
        .map(|path| HostFile::open(&path))
        .collect::<Result<_, _>>()
        .map_err(|err| format!("could not open image segment: {err}"))?;
    if segments.is_empty() {
        return Err("usage: inspect_gamecube_image <first-file> [next-file ...]".into());
    }
    let mut image = SplitImage::new(&mut segments).map_err(|err| format!("{err:?}"))?;
    let header = GameCubeHeader::read(&mut image).map_err(|err| format!("{err:?}"))?;
    println!(
        "GameCube id={:02X?} disc={} revision={} bytes={}",
        header.id,
        header.disc_number,
        header.revision,
        image.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    match inspect() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
