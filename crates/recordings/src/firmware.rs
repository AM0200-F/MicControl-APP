//! Putting an official firmware file on a DJI Mic 2 or DJI Mic (2021).
//!
//! DJI updates those two models from a `.bin` downloaded from its website:
//! copied to the root of the transmitter's or receiver's USB drive, the unit
//! installs it by itself once it's unplugged. This module does the copy
//! carefully. It writes to a hidden `.part` file, syncs it, reads it back and
//! compares it byte for byte with the download before giving it its real name,
//! so the unit never sees a half-written file. It never removes or replaces
//! anything already on the drive.
//!
//! The Mic 3 and the Mic Mini are updated by DJI Mimo instead, over a protocol
//! that isn't documented; they're not handled here.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::scan::{mount_points, Scanner};

const CHUNK: usize = 1 << 20;

/// A mounted drive the firmware could go on.
#[derive(Debug, Clone, Serialize)]
pub struct Drive {
    pub path: PathBuf,
    /// Volume label, or the path when it has none.
    pub name: String,
    /// It holds a DJI transmitter's recordings folder.
    pub dji_transmitter: bool,
    /// The model its recordings name, e.g. `MIC 3`.
    pub model: Option<String>,
    /// A Mic 3 or Mic Mini, which DJI Mimo updates: no `.bin` goes on it.
    pub needs_mimo: bool,
    /// `.bin` files already at the root, which the unit may pick up instead.
    pub bins: Vec<String>,
}

/// Why the firmware couldn't be put on the drive. Serialised as
/// `{"kind": "...", "detail": "..."}` so the app can translate it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "kebab-case")]
pub enum Error {
    /// The file doesn't end in `.bin`.
    NotBin,
    /// The file is empty or can't be read.
    BadFile(String),
    /// The destination isn't a mounted drive's root.
    NotADrive,
    /// The drive is a model DJI Mimo updates (the detail names it).
    NeedsMimo(String),
    /// The firmware file already lives on that drive.
    SameFile,
    /// A different file with that name is already on the drive.
    Exists(String),
    /// The drive is full.
    NoSpace,
    /// The copy read back differently from the download.
    Mismatch,
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotBin => write!(f, "the firmware file must be a .bin downloaded from dji.com"),
            Error::BadFile(e) => write!(f, "can't read the firmware file: {e}"),
            Error::NotADrive => write!(f, "that isn't a connected drive"),
            Error::NeedsMimo(model) => write!(f, "{model} is updated with the DJI Mimo app, not with a file"),
            Error::SameFile => write!(f, "the firmware file is already on that drive"),
            Error::Exists(name) => write!(f, "a different {name} is already on the drive; delete it first"),
            Error::NoSpace => write!(f, "there isn't enough free space on the drive"),
            Error::Mismatch => write!(f, "the copy on the drive doesn't match the downloaded file"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Error::NoSpace,
            _ => Error::Io(e.to_string()),
        }
    }
}

/// How the copy went.
#[derive(Debug, Clone, Serialize)]
pub struct Installed {
    /// Where the firmware is now.
    pub dest: PathBuf,
    pub bytes: u64,
    /// The same file was already there; nothing was written.
    pub already_there: bool,
    /// Other `.bin` files at the drive's root, left alone.
    pub other_bins: Vec<String>,
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn is_bin(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin"))
}

/// `.bin` files at the root of `drive`, sorted.
fn bins_at(drive: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(drive)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.') && is_bin(Path::new(n)))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// The system drive on Windows (`C:\` usually), which is never a microphone.
fn is_system_drive(p: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    p.to_string_lossy().to_ascii_uppercase().starts_with(&sys.to_ascii_uppercase())
}

/// `MIC 3`, `MIC MINI`… : the models whose recordings say they're updated
/// through DJI Mimo.
fn mimo_only(model: &str) -> bool {
    let m = model.to_ascii_uppercase();
    m.contains("MIC 3") || m.contains("MIC3") || m.contains("MINI")
}

fn describe(scanner: &Scanner, path: PathBuf) -> Drive {
    let name = file_name(&path);
    let tx = scanner.scan_drive(&path);
    let model = tx.as_ref().and_then(|t| t.model.clone());
    Drive {
        name: if name.is_empty() { path.to_string_lossy().into_owned() } else { name },
        dji_transmitter: tx.is_some(),
        needs_mimo: model.as_deref().is_some_and(mimo_only),
        model,
        bins: bins_at(&path),
        path,
    }
}

/// Removable drives mounted now (the system drive left out).
pub fn drives() -> Vec<Drive> {
    let scanner = Scanner::new();
    mount_points()
        .into_iter()
        .filter(|p| !is_system_drive(p) && !is_system_volume(p))
        .map(|p| describe(&scanner, p))
        .collect()
}

/// Is `drive` one of the mounted drives? Guards against the app being handed
/// an arbitrary folder.
pub fn is_mounted(drive: &Path) -> bool {
    mount_points().iter().any(|p| p == drive) && !is_system_drive(drive) && !is_system_volume(drive)
}

/// Can firmware go on `drive`: mounted, and not a model DJI Mimo updates.
/// Call before [`install`].
pub fn check_drive(drive: &Path) -> Result<(), Error> {
    if !is_mounted(drive) {
        return Err(Error::NotADrive);
    }
    match describe(&Scanner::new(), drive.to_path_buf()) {
        Drive { needs_mimo: true, model, .. } => Err(Error::NeedsMimo(model.unwrap_or_default())),
        _ => Ok(()),
    }
}

/// Copy `bin` to the root of `drive` and check it. `progress(done, total)`
/// is called as bytes are written. The caller checks `drive` first with
/// [`check_drive`]; this only checks it's a folder.
pub fn install(bin: &Path, drive: &Path, mut progress: impl FnMut(u64, u64)) -> Result<Installed, Error> {
    if !is_bin(bin) {
        return Err(Error::NotBin);
    }
    let meta = fs::metadata(bin).map_err(|e| Error::BadFile(e.to_string()))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(Error::BadFile("empty file".into()));
    }
    if !drive.is_dir() {
        return Err(Error::NotADrive);
    }
    let size = meta.len();
    let name = file_name(bin);
    let dest = drive.join(&name);

    // Picked straight off the drive: it's already where it needs to be.
    if let (Ok(a), Ok(b)) = (fs::canonicalize(bin), fs::canonicalize(&dest)) {
        if a == b {
            return Err(Error::SameFile);
        }
    }

    let other_bins = |dest_name: &str| bins_at(drive).into_iter().filter(|n| n != dest_name).collect();

    if dest.exists() {
        if same_contents(bin, &dest)? {
            progress(size, size);
            return Ok(Installed { other_bins: other_bins(&name), dest, bytes: size, already_there: true });
        }
        return Err(Error::Exists(name));
    }

    let part = drive.join(format!(".{name}.part"));
    let result = (|| -> Result<(), Error> {
        let mut input = File::open(bin).map_err(|e| Error::BadFile(e.to_string()))?;
        let mut output = File::create(&part)?;
        let mut buf = vec![0u8; CHUNK];
        let mut done = 0u64;
        progress(0, size);
        loop {
            let n = input.read(&mut buf).map_err(|e| Error::BadFile(e.to_string()))?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, size);
        }
        if done != size {
            return Err(Error::BadFile(format!("read {done} of {size} bytes")));
        }
        output.sync_all()?;
        drop(output);
        if !same_contents(bin, &part)? {
            return Err(Error::Mismatch);
        }
        fs::rename(&part, &dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
        remove_apple_double(drive, &format!(".{name}.part"));
    }
    result?;
    remove_apple_double(drive, &name);
    Ok(Installed { other_bins: other_bins(&name), dest, bytes: size, already_there: false })
}

/// macOS keeps a file's extended attributes (it tags every new file with
/// `com.apple.provenance`) in a `._<name>` companion on FAT and exFAT drives.
/// That companion also ends in `.bin`, and the unit might take it for the
/// firmware, so it goes.
fn remove_apple_double(drive: &Path, name: &str) {
    if cfg!(target_os = "macos") {
        let _ = fs::remove_file(drive.join(format!("._{name}")));
    }
}

/// Volumes on macOS that are never a microphone.
fn is_system_volume(p: &Path) -> bool {
    let name = file_name(p);
    name.starts_with('.')
        || name.starts_with("com.apple.")
        || (cfg!(target_os = "macos") && matches!(name.as_str(), "Recovery" | "Preboot" | "VM" | "Update" | "Data"))
}

/// Do `a` and `b` hold the same bytes?
fn same_contents(a: &Path, b: &Path) -> Result<bool, Error> {
    let (ma, mb) = (fs::metadata(a)?, fs::metadata(b)?);
    if ma.len() != mb.len() {
        return Ok(false);
    }
    let (mut fa, mut fb) = (File::open(a)?, File::open(b)?);
    let (mut ba, mut bb) = (vec![0u8; CHUNK], vec![0u8; CHUNK]);
    loop {
        let n = read_full(&mut fa, &mut ba)?;
        let m = read_full(&mut fb, &mut bb)?;
        if n != m || ba[..n] != bb[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

/// Fill `buf` unless the file ends first; returns how much was read.
fn read_full(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    fn write(p: &Path, bytes: &[u8]) {
        fs::write(p, bytes).unwrap();
    }

    fn firmware(dir: &TestDir, name: &str, len: usize) -> PathBuf {
        let p = dir.path().join(name);
        let bytes: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
        write(&p, &bytes);
        p
    }

    #[test]
    fn copies_to_the_drive_root() {
        let dl = TestDir::new("fw-dl");
        let drive = TestDir::new("fw-drive");
        let bin = firmware(&dl, "wm_mic2_rx_v01.bin", CHUNK * 2 + 123);
        let mut last = (0, 0);
        let out = install(&bin, drive.path(), |d, t| last = (d, t)).unwrap();
        assert!(!out.already_there);
        assert_eq!(out.dest, drive.path().join("wm_mic2_rx_v01.bin"));
        assert_eq!(fs::read(&out.dest).unwrap(), fs::read(&bin).unwrap());
        assert_eq!(last, (out.bytes, out.bytes));
        let names: Vec<_> = fs::read_dir(drive.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names.len(), 1, "no .part left behind: {names:?}");
    }

    #[test]
    fn the_same_file_twice_is_fine() {
        let dl = TestDir::new("fw-dl");
        let drive = TestDir::new("fw-drive");
        let bin = firmware(&dl, "fw.bin", 1000);
        install(&bin, drive.path(), |_, _| {}).unwrap();
        let again = install(&bin, drive.path(), |_, _| {}).unwrap();
        assert!(again.already_there);
    }

    #[test]
    fn never_replaces_a_different_file() {
        let dl = TestDir::new("fw-dl");
        let drive = TestDir::new("fw-drive");
        let bin = firmware(&dl, "fw.bin", 1000);
        write(&drive.path().join("fw.bin"), b"older firmware");
        assert_eq!(install(&bin, drive.path(), |_, _| {}).unwrap_err(), Error::Exists("fw.bin".into()));
        assert_eq!(fs::read(drive.path().join("fw.bin")).unwrap(), b"older firmware");
    }

    #[test]
    fn reports_other_bins_and_leaves_them() {
        let dl = TestDir::new("fw-dl");
        let drive = TestDir::new("fw-drive");
        write(&drive.path().join("old.BIN"), b"x");
        let bin = firmware(&dl, "new.bin", 10);
        let out = install(&bin, drive.path(), |_, _| {}).unwrap();
        assert_eq!(out.other_bins, vec!["old.BIN".to_string()]);
        assert!(drive.path().join("old.BIN").exists());
    }

    #[test]
    fn rejects_bad_input() {
        let dl = TestDir::new("fw-dl");
        let drive = TestDir::new("fw-drive");
        let zip = firmware(&dl, "fw.zip", 10);
        assert_eq!(install(&zip, drive.path(), |_, _| {}).unwrap_err(), Error::NotBin);
        let empty = firmware(&dl, "empty.bin", 0);
        assert!(matches!(install(&empty, drive.path(), |_, _| {}), Err(Error::BadFile(_))));
        let bin = firmware(&dl, "fw.bin", 10);
        assert_eq!(install(&bin, &drive.path().join("missing"), |_, _| {}).unwrap_err(), Error::NotADrive);
        assert_eq!(install(&bin, dl.path(), |_, _| {}).unwrap_err(), Error::SameFile);
    }

    #[test]
    fn compares_contents() {
        let dir = TestDir::new("fw-cmp");
        let a = firmware(&dir, "a.bin", CHUNK + 5);
        let b = dir.path().join("b.bin");
        let mut bytes = fs::read(&a).unwrap();
        write(&b, &bytes);
        assert!(same_contents(&a, &b).unwrap());
        *bytes.last_mut().unwrap() ^= 1;
        write(&b, &bytes);
        assert!(!same_contents(&a, &b).unwrap());
    }

    #[test]
    fn mimo_models() {
        assert!(mimo_only("MIC 3"));
        assert!(mimo_only("Mic Mini"));
        assert!(!mimo_only("MIC 2"));
        assert!(!mimo_only("DJI MIC"));
    }
}
