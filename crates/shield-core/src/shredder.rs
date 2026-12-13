use crate::models::ShredResult;
use crate::safety::validate_path_for_destructive_op;
use rand::RngCore;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Securely overwrites a regular file (random pass + zero pass + fsync) and unlinks it.
/// Strictly guarded by `safety::validate_path_for_destructive_op`.
pub fn shred_files(paths: &[PathBuf]) -> ShredResult {
    let mut shredded_paths = Vec::new();
    let mut rejected_paths = Vec::new();
    let mut failed_paths = Vec::new();

    for path in paths {
        let canonical = match validate_path_for_destructive_op(path) {
            Ok(c) => c,
            Err(err) => {
                rejected_paths.push((path.clone(), err.to_string()));
                continue;
            }
        };

        if !canonical.is_file() {
            rejected_paths.push((
                canonical,
                "File Shredder hanya menerima file reguler (bukan direktori).".to_string(),
            ));
            continue;
        }

        match overwrite_and_unlink(&canonical) {
            Ok(()) => shredded_paths.push(canonical),
            Err(e) => failed_paths.push((canonical, e.to_string())),
        }
    }

    ShredResult {
        shredded_paths,
        rejected_paths,
        failed_paths,
    }
}

fn overwrite_and_unlink(path: &Path) -> std::io::Result<()> {
    let len = fs::metadata(path)?.len();
    let mut file = OpenOptions::new().write(true).open(path)?;

    let chunk_size = 64 * 1024;
    let mut rng = rand::thread_rng();
    let mut buf = vec![0u8; chunk_size];

    // Pass 1 & 2: Cryptographically random bytes
    for _ in 0..2 {
        file.seek(SeekFrom::Start(0))?;
        let mut remaining = len;
        while remaining > 0 {
            let to_write = (remaining as usize).min(chunk_size);
            rng.fill_bytes(&mut buf[..to_write]);
            file.write_all(&buf[..to_write])?;
            remaining -= to_write as u64;
        }
        file.sync_all()?;
    }

    // Pass 3: Zero fill
    buf.fill(0);
    file.seek(SeekFrom::Start(0))?;
    let mut remaining = len;
    while remaining > 0 {
        let to_write = (remaining as usize).min(chunk_size);
        file.write_all(&buf[..to_write])?;
        remaining -= to_write as u64;
    }
    file.sync_all()?;
    drop(file);

    fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn shredder_refuses_system_paths_and_shreds_temp_file() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("secret.txt");
        fs::write(&target, b"top secret data").unwrap();

        let res = shred_files(&[PathBuf::from("/System"), target.clone()]);
        assert_eq!(res.rejected_paths.len(), 1);
        assert_eq!(res.shredded_paths.len(), 1);
        assert!(!target.exists());
        assert!(Path::new("/System").exists());
    }
}
