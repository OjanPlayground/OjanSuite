use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Critical macOS system directories that MUST NEVER be scanned for deletion or touched.
pub const PROTECTED_SYSTEM_PREFIXES: &[&str] = &[
    "/System",
    "/usr",
    "/bin",
    "/sbin",
    "/private/var/vm",
    "/var/vm",
    "/Library/Apple",
    "/dev",
    "/private/etc",
    "/etc",
    "/cores",
];

/// Top-level user directories that must not be deleted as a whole.
/// (Children inside them may be evaluated, but the folder itself is protected.)
const PROTECTED_EXACT_HOME_CHILDREN: &[&str] = &[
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
    #[error("Path sistem dilindungi dan dilarang dimodifikasi: {0}")]
    ProtectedSystemPath(PathBuf),

    #[error("Symlink mengarah ke path sistem yang dilindungi: {0} -> {1}")]
    SymlinkToProtected(PathBuf, PathBuf),

    #[error("Direktori utama pengguna dilindungi dari penghapusan: {0}")]
    ProtectedUserRoot(PathBuf),

    #[error("Path tidak ditemukan: {0}")]
    NotFound(PathBuf),

    #[error("Path tidak valid atau relatif: {0}")]
    InvalidPath(PathBuf),
}

/// Checks whether a path is inside or equal to a hardcoded macOS system directory.
pub fn is_protected_system_path(path: &Path) -> bool {
    if path == Path::new("/") {
        return true;
    }

    for prefix in PROTECTED_SYSTEM_PREFIXES {
        let p = Path::new(prefix);
        if path == p || path.starts_with(p) {
            return true;
        }
    }

    // Protect /Volumes mount root and /Applications root itself
    if path == Path::new("/Volumes") || path == Path::new("/Applications") || path == Path::new("/Users") {
        return true;
    }

    false
}

/// Checks whether a path is the user's home directory or a protected top-level user directory itself.
pub fn is_protected_user_root(path: &Path) -> bool {
    if let Some(home) = dirs::home_dir() {
        if path == home {
            return true;
        }
        for child in PROTECTED_EXACT_HOME_CHILDREN {
            if path == home.join(child) {
                return true;
            }
        }
        // Protect core ~/Library top-level subdirectories themselves
        let lib = home.join("Library");
        for sub in ["Application Support", "Caches", "Containers", "Preferences", "Keychains"] {
            if path == lib.join(sub) {
                return true;
            }
        }
    }
    false
}

/// Validates a path BEFORE any cleanup/Trash operation.
/// Resolves symlinks and checks both the raw path and canonical target against all guardrails.
pub fn validate_path_for_cleanup(path: &Path) -> Result<PathBuf, SafetyError> {
    if !path.is_absolute() {
        return Err(SafetyError::InvalidPath(path.to_path_buf()));
    }

    if is_protected_system_path(path) {
        return Err(SafetyError::ProtectedSystemPath(path.to_path_buf()));
    }

    if is_protected_user_root(path) {
        return Err(SafetyError::ProtectedUserRoot(path.to_path_buf()));
    }

    // Check symlink metadata first (does not follow symlinks)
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

    // Canonicalize existing path to catch `..` traversals or firmlinks into protected areas
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if is_protected_system_path(&canonical) {
        return Err(SafetyError::ProtectedSystemPath(canonical));
    }
    if is_protected_user_root(&canonical) {
        return Err(SafetyError::ProtectedUserRoot(canonical));
    }

    Ok(canonical)
}

/// Fast check used during read-only scanning to skip protected system directories immediately.
pub fn should_skip_during_scan(path: &Path) -> bool {
    for prefix in PROTECTED_SYSTEM_PREFIXES {
        if path.starts_with(prefix) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    #[test]
    fn blocks_critical_macos_system_paths() {
        let forbidden = [
            "/",
            "/System",
            "/System/Library/CoreServices",
            "/usr",
            "/usr/bin/ls",
            "/bin",
            "/sbin",
            "/private/var/vm",
            "/private/var/vm/swapfile0",
            "/Library/Apple",
            "/Applications",
        ];

        for p in forbidden {
            let res = validate_path_for_cleanup(Path::new(p));
            assert!(
                matches!(res, Err(SafetyError::ProtectedSystemPath(_))),
                "Expected ProtectedSystemPath for {p}, got {res:?}"
            );
        }
    }

    #[test]
    fn blocks_home_and_top_level_user_dirs() {
        if let Some(home) = dirs::home_dir() {
            assert!(matches!(
                validate_path_for_cleanup(&home),
                Err(SafetyError::ProtectedUserRoot(_))
            ));
            assert!(matches!(
                validate_path_for_cleanup(&home.join("Documents")),
                Err(SafetyError::ProtectedUserRoot(_))
            ));
            assert!(matches!(
                validate_path_for_cleanup(&home.join("Library/Caches")),
                Err(SafetyError::ProtectedUserRoot(_))
            ));
        }
    }

    #[test]
    fn blocks_symlink_pointing_to_protected_system_path() {
        let dir = tempdir().unwrap();
        let link = dir.path().join("sneaky_link");
        symlink("/System", &link).unwrap();

        let res = validate_path_for_cleanup(&link);
        assert!(
            matches!(res, Err(SafetyError::SymlinkToProtected(_, _))),
            "Expected SymlinkToProtected, got {res:?}"
        );
    }

    #[test]
    fn allows_regular_temp_cache_file() {
        let dir = tempdir().unwrap();
        let cache_file = dir.path().join("old_installer.dmg");
        fs::write(&cache_file, b"test").unwrap();

        let res = validate_path_for_cleanup(&cache_file);
        assert!(res.is_ok(), "Expected regular temp file to pass, got {res:?}");
    }
}
