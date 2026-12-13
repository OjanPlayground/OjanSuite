use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Critical macOS system directories that MUST NEVER be quarantined or shredded.
pub const PROTECTED_SYSTEM_PREFIXES: &[&str] = &[
    "/System",
    "/usr",
    "/bin",
    "/sbin",
    "/private/var/vm",
    "/var/vm",
    "/Library/Apple",
    "/dev",
    "/etc",
    "/private/etc",
    "/cores",
];

const PROTECTED_HOME_CHILDREN: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Library",
    "Movies",
    "Music",
    "Pictures",
    "Public",
    "Applications",
    ".ssh",
    ".gnupg",
];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SafetyError {
    #[error("Path sistem macOS dilindungi dan dilarang disentuh: {0}")]
    ProtectedSystemPath(PathBuf),

    #[error("Symlink mengarah ke path sistem yang dilindungi: {0} -> {1}")]
    SymlinkToProtected(PathBuf, PathBuf),

    #[error("Direktori utama pengguna dilindungi: {0}")]
    ProtectedUserRoot(PathBuf),

    #[error("Path tidak ditemukan: {0}")]
    NotFound(PathBuf),

    #[error("Path harus berupa path absolut: {0}")]
    InvalidPath(PathBuf),
}

pub fn is_protected_system_path(path: &Path) -> bool {
    if path == Path::new("/")
        || path == Path::new("/Volumes")
        || path == Path::new("/Applications")
        || path == Path::new("/Users")
    {
        return true;
    }
    PROTECTED_SYSTEM_PREFIXES
        .iter()
        .any(|prefix| path == Path::new(prefix) || path.starts_with(prefix))
}

pub fn is_protected_user_root(path: &Path) -> bool {
    if let Some(home) = dirs::home_dir() {
        if path == home {
            return true;
        }
        if PROTECTED_HOME_CHILDREN
            .iter()
            .any(|child| path == home.join(child))
        {
            return true;
        }
        let lib = home.join("Library");
        for sub in ["Application Support", "Keychains", "Preferences", "Containers"] {
            if path == lib.join(sub) {
                return true;
            }
        }
    }
    false
}

/// Validates any path before Quarantine or File Shredder execution.
pub fn validate_path_for_destructive_op(path: &Path) -> Result<PathBuf, SafetyError> {
    if !path.is_absolute() {
        return Err(SafetyError::InvalidPath(path.to_path_buf()));
    }
    if is_protected_system_path(path) {
        return Err(SafetyError::ProtectedSystemPath(path.to_path_buf()));
    }
    if is_protected_user_root(path) {
        return Err(SafetyError::ProtectedUserRoot(path.to_path_buf()));
    }

    let meta = fs::symlink_metadata(path).map_err(|_| SafetyError::NotFound(path.to_path_buf()))?;
    if meta.file_type().is_symlink() {
        if let Ok(resolved) = fs::canonicalize(path) {
            if is_protected_system_path(&resolved) || is_protected_user_root(&resolved) {
                return Err(SafetyError::SymlinkToProtected(
                    path.to_path_buf(),
                    resolved,
                ));
            }
        }
    }

    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if is_protected_system_path(&canonical) {
        return Err(SafetyError::ProtectedSystemPath(canonical));
    }
    if is_protected_user_root(&canonical) {
        return Err(SafetyError::ProtectedUserRoot(canonical));
    }

    Ok(canonical)
}

pub fn is_permission_denied(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(libc::EPERM) | Some(libc::EACCES))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    #[test]
    fn rejects_critical_system_paths() {
        for p in [
            "/",
            "/System",
            "/System/Library",
            "/usr/bin/env",
            "/bin/sh",
            "/sbin/mount",
            "/private/var/vm",
            "/Library/Apple",
            "/Applications",
        ] {
            let res = validate_path_for_destructive_op(Path::new(p));
            assert!(
                matches!(res, Err(SafetyError::ProtectedSystemPath(_))),
                "Expected ProtectedSystemPath for {p}, got {res:?}"
            );
        }
    }

    #[test]
    fn rejects_home_root_and_symlink_escape() {
        if let Some(home) = dirs::home_dir() {
            assert!(matches!(
                validate_path_for_destructive_op(&home),
                Err(SafetyError::ProtectedUserRoot(_))
            ));
            assert!(matches!(
                validate_path_for_destructive_op(&home.join("Documents")),
                Err(SafetyError::ProtectedUserRoot(_))
            ));
        }

        let dir = tempdir().unwrap();
        let link = dir.path().join("escape_link");
        symlink("/System", &link).unwrap();
        assert!(matches!(
            validate_path_for_destructive_op(&link),
            Err(SafetyError::SymlinkToProtected(_, _))
        ));
    }
}
