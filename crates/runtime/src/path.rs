//! Resolved file paths and lossless single-line path encoding for the recent list and IPC records.
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// A note's path with symbolic links resolved, or its parent folder resolved when the file does not exist yet.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalPath(PathBuf);

impl CanonicalPath {
    /// Resolve `path` to its canonical file location.
    pub fn resolve(path: &Path) -> io::Result<Self> {
        let abs = std::path::absolute(path)?;
        if let Ok(real) = std::fs::canonicalize(&abs) {
            return Ok(Self(real));
        }
        let dir = abs.parent().and_then(|d| std::fs::canonicalize(d).ok());
        match (dir, abs.file_name()) {
            (Some(dir), Some(name)) => Ok(Self(dir.join(name))),
            _ => Ok(Self(abs)),
        }
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.0
    }

    pub fn file_stem(&self) -> String {
        self.0
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

impl AsRef<Path> for CanonicalPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl std::borrow::Borrow<Path> for CanonicalPath {
    fn borrow(&self) -> &Path {
        &self.0
    }
}

impl fmt::Display for CanonicalPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.display())
    }
}

/// Encode `path` losslessly into one line with no control bytes, spaces, or non-ASCII bytes.
pub fn encode_path(path: &Path) -> String {
    #[cfg(unix)]
    let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str());
    #[cfg(windows)]
    let wide_buf: Vec<u8>;
    #[cfg(windows)]
    let bytes: &[u8] = match path.to_str() {
        Some(s) => s.as_bytes(),
        None => {
            wide_buf = std::iter::once(0u8)
                .chain(
                    std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str())
                        .flat_map(u16::to_le_bytes),
                )
                .collect();
            &wide_buf
        }
    };
    #[cfg(not(any(unix, windows)))]
    let lossy = path.to_string_lossy();
    #[cfg(not(any(unix, windows)))]
    let bytes = lossy.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b <= 0x20 || b >= 0x7f || b == b'%' {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("%{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
    out
}

/// Decode a single-line path produced by [`encode_path`] (also handles `file://` percent-escapes).
pub fn decode_path(raw: &str) -> Option<PathBuf> {
    if raw.is_empty() {
        return None;
    }
    let (b, mut out, mut i) = (raw.as_bytes(), Vec::with_capacity(raw.len()), 0);
    while i < b.len() {
        if b[i] == b'%' {
            let pair = b.get(i + 1..i + 3)?;
            if !pair.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let hex = std::str::from_utf8(pair).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    #[cfg(unix)]
    return Some(PathBuf::from(
        <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(&out),
    ));
    #[cfg(windows)]
    if let Some(rest) = out.strip_prefix(&[0]) {
        if !rest.len().is_multiple_of(2) {
            return None;
        }
        let wide: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        return Some(PathBuf::from(
            <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&wide),
        ));
    }
    #[cfg(not(unix))]
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}
