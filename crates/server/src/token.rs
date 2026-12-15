//! The server's access token (specs/003-home-server research R6; data-model.md §2 Server
//! token): 32 random bytes from the OS, base64url without padding (43 characters), in
//! `<data_dir>/server/token` readable only by the user. Compared in constant time.

use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use offlinegloss_core::paths::Paths;

/// Length of a token in characters.
pub const TOKEN_LEN: usize = 43;

/// Errors reading or writing the token file.
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the system random number generator failed: {0}")]
    Random(String),
}

/// `<data_dir>/server/token`.
pub fn token_path(paths: &Paths) -> PathBuf {
    paths.data_dir().join("server").join("token")
}

/// The stored token, if there is a valid one.
pub fn read(paths: &Paths) -> Result<Option<String>, TokenError> {
    let path = token_path(paths);
    match std::fs::read_to_string(&path) {
        Ok(s) => {
            let t = s.trim();
            Ok(is_valid(t).then(|| t.to_owned()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(TokenError::Io {
            action: "read",
            path,
            source,
        }),
    }
}

/// The stored token, or a new one written to the file when there is none (first `serve`).
pub fn load_or_create(paths: &Paths) -> Result<String, TokenError> {
    match read(paths)? {
        Some(t) => Ok(t),
        None => create_new(paths),
    }
}

/// Writes a new token, replacing the old one (`server token --new`).
pub fn create_new(paths: &Paths) -> Result<String, TokenError> {
    let token = generate()?;
    write(&token_path(paths), &token)?;
    Ok(token)
}

/// A new random token. It never starts with `-`, so it can follow a command-line option
/// (`--token <T>`, `config set remote.token <T>`) without being read as one.
pub fn generate() -> Result<String, TokenError> {
    loop {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| TokenError::Random(e.to_string()))?;
        let t = base64url(&bytes);
        if !t.starts_with('-') {
            return Ok(t);
        }
    }
}

fn is_valid(t: &str) -> bool {
    t.len() == TOKEN_LEN
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Writes `token` atomically (temporary file in the same directory, then rename), mode 0600
/// on Unix.
fn write(path: &Path, token: &str) -> Result<(), TokenError> {
    let io = |action, source| TokenError::Io {
        action,
        path: path.to_owned(),
        source,
    };
    let dir = path.parent().expect("token path has a parent");
    std::fs::create_dir_all(dir).map_err(|e| io("create the directory of", e))?;
    let tmp = path.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp).map_err(|e| io("write", e))?;
    // A leftover temporary file from another umask keeps its mode: set it explicitly.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| io("write", e))?;
    }
    writeln!(f, "{token}")
        .and_then(|()| f.sync_all())
        .map_err(|e| io("write", e))?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(|e| io("write", e))
}

/// Base64url without padding (RFC 4648 §5).
fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

/// Compares two byte strings in time that depends only on their lengths.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y));
    std::hint::black_box(diff) == 0
}

/// `--no-auth` is allowed only when every listen address is loopback (FR-011).
pub fn check_no_auth(listen: &[SocketAddr]) -> Result<(), String> {
    match listen.iter().find(|a| !a.ip().is_loopback()) {
        Some(a) => Err(format!(
            "--no-auth is allowed only on this machine's own addresses (127.0.0.1, [::1]); \
             {a} is reachable from other devices"
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use offlinegloss_core::test_util::TestData;

    #[test]
    fn created_with_43_url_safe_chars_and_mode_0600() {
        let d = TestData::new();
        let t = load_or_create(&d.paths).unwrap();
        assert_eq!(t.len(), TOKEN_LEN);
        assert!(is_valid(&t), "{t}");
        let path = token_path(&d.paths);
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), t);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn reused_on_restart_and_replaced_by_new() {
        let d = TestData::new();
        let first = load_or_create(&d.paths).unwrap();
        assert_eq!(load_or_create(&d.paths).unwrap(), first);
        assert_eq!(read(&d.paths).unwrap().as_deref(), Some(first.as_str()));
        let second = create_new(&d.paths).unwrap();
        assert_ne!(second, first);
        assert_eq!(load_or_create(&d.paths).unwrap(), second);
    }

    #[test]
    fn a_damaged_file_is_replaced() {
        let d = TestData::new();
        let path = token_path(&d.paths);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "short\n").unwrap();
        assert_eq!(read(&d.paths).unwrap(), None);
        assert_eq!(load_or_create(&d.paths).unwrap().len(), TOKEN_LEN);
    }

    #[test]
    fn tokens_differ() {
        assert_ne!(generate().unwrap(), generate().unwrap());
    }

    #[test]
    fn base64url_matches_rfc4648_vectors() {
        // RFC 4648 §10 vectors without padding.
        for (input, want) in [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64url(input.as_bytes()), want);
        }
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(base64url(&[0u8; 32]).len(), TOKEN_LEN);
    }

    #[test]
    fn constant_time_compare() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn no_auth_only_on_loopback() {
        let a = |s: &str| s.parse::<SocketAddr>().unwrap();
        assert!(check_no_auth(&[a("127.0.0.1:7737"), a("[::1]:7737")]).is_ok());
        let e = check_no_auth(&[a("127.0.0.1:7737"), a("0.0.0.0:7737")]).unwrap_err();
        assert!(e.contains("0.0.0.0:7737"), "{e}");
        assert!(check_no_auth(&[a("192.168.1.20:7737")]).is_err());
        assert!(check_no_auth(&[a("[::]:7737")]).is_err());
    }

    #[test]
    fn tokens_never_start_with_a_hyphen() {
        for _ in 0..500 {
            assert!(!generate().unwrap().starts_with('-'));
        }
    }
}
