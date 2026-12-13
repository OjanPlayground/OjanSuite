use crate::models::QuarantineRecord;
use crate::safety::validate_path_for_destructive_op;
use crate::scanner::compute_sha256;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use chrono::Utc;
use rand::RngCore;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Encrypted Quarantine Vault.
/// Suspicious files are encrypted with ChaCha20-Poly1305 so they cannot be executed
/// while stored, and can be restored 1:1 or permanently deleted on user confirmation.
pub struct QuarantineVault {
    base_dir: PathBuf,
}

impl QuarantineVault {
    pub fn new(base_dir: PathBuf) -> Self {
        Self { base_dir }
    }

    pub fn default_location() -> Self {
        let base = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("OjanShield")
            .join("quarantine");
        Self { base_dir: base }
    }

    fn manifest_path(&self) -> PathBuf {
        self.base_dir.join("manifest.json")
    }

    fn key_path(&self) -> PathBuf {
        self.base_dir.join(".vault.key")
    }

    fn ensure_key(&self) -> Result<[u8; 32], String> {
        fs::create_dir_all(&self.base_dir).map_err(|e| e.to_string())?;
        let kp = self.key_path();
        if kp.exists() {
            let bytes = fs::read(&kp).map_err(|e| e.to_string())?;
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Ok(key);
            }
        }
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        fs::write(&kp, &key).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&kp, fs::Permissions::from_mode(0o600));
        }
        Ok(key)
    }

    pub fn list(&self) -> Vec<QuarantineRecord> {
        let mp = self.manifest_path();
        let Ok(raw) = fs::read_to_string(mp) else {
            return Vec::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn save_manifest(&self, records: &[QuarantineRecord]) -> Result<(), String> {
        fs::create_dir_all(&self.base_dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(records).map_err(|e| e.to_string())?;
        fs::write(self.manifest_path(), json).map_err(|e| e.to_string())
    }

    /// Encrypts and moves a validated file into the quarantine vault.
    pub fn quarantine_file(&self, path: &Path, threat_name: &str) -> Result<QuarantineRecord, String> {
        let canonical = validate_path_for_destructive_op(path).map_err(|e| e.to_string())?;
        if !canonical.is_file() {
            return Err("Hanya file reguler yang dapat dikarantina.".to_string());
        }

        let key_bytes = self.ensure_key()?;
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));

        let plaintext = fs::read(&canonical).map_err(|e| format!("Gagal membaca file: {}", e))?;
        let size_bytes = plaintext.len() as u64;
        let sha256 = compute_sha256(&canonical).unwrap_or_default();

        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_ref())
            .map_err(|_| "Gagal mengenkripsi file karantina".to_string())?;

        // Store nonce (12 bytes) || ciphertext
        let mut blob = Vec::with_capacity(12 + ciphertext.len());
        blob.extend_from_slice(&nonce_bytes);
        blob.extend_from_slice(&ciphertext);

        let id = Uuid::new_v4().to_string();
        let encrypted_file = self.base_dir.join(format!("{}.qvault", id));
        fs::write(&encrypted_file, &blob).map_err(|e| format!("Gagal menulis file karantina: {}", e))?;

        // Remove original only AFTER encrypted copy is safely written
        fs::remove_file(&canonical).map_err(|e| {
            let _ = fs::remove_file(&encrypted_file);
            format!("Gagal menghapus file asli setelah enkripsi: {}", e)
        })?;

        let record = QuarantineRecord {
            id,
            original_path: canonical,
            encrypted_file,
            threat_name: threat_name.to_string(),
            sha256,
            size_bytes,
            quarantined_at: Utc::now(),
        };

        let mut records = self.list();
        records.push(record.clone());
        self.save_manifest(&records)?;
        Ok(record)
    }

    /// Decrypts and restores a quarantined file back to its original path.
    pub fn restore_file(&self, id: &str) -> Result<PathBuf, String> {
        let mut records = self.list();
        let pos = records
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| "Item karantina tidak ditemukan.".to_string())?;
        let rec = records[pos].clone();

        let key_bytes = self.ensure_key()?;
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));

        let blob = fs::read(&rec.encrypted_file).map_err(|e| format!("Gagal membaca karantina: {}", e))?;
        if blob.len() < 12 {
            return Err("File karantina rusak.".to_string());
        }
        let nonce = Nonce::from_slice(&blob[..12]);
        let plaintext = cipher
            .decrypt(nonce, &blob[12..])
            .map_err(|_| "Gagal mendekripsi file karantina.".to_string())?;

        if let Some(parent) = rec.original_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&rec.original_path, plaintext)
            .map_err(|e| format!("Gagal memulihkan file ke path asli: {}", e))?;
        let _ = fs::remove_file(&rec.encrypted_file);

        records.remove(pos);
        self.save_manifest(&records)?;
        Ok(rec.original_path)
    }

    /// Permanently deletes an encrypted quarantine item.
    pub fn delete_permanently(&self, id: &str) -> Result<(), String> {
        let mut records = self.list();
        let pos = records
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| "Item karantina tidak ditemukan.".to_string())?;
        let rec = records.remove(pos);
        if rec.encrypted_file.exists() {
            let _ = fs::remove_file(&rec.encrypted_file);
        }
        self.save_manifest(&records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn quarantine_encrypts_and_restores_roundtrip() {
        let vault_dir = tempdir().unwrap();
        let work_dir = tempdir().unwrap();
        let suspect = work_dir.path().join("suspect.sh");
        let original_bytes = b"echo suspicious payload";
        fs::write(&suspect, original_bytes).unwrap();

        let vault = QuarantineVault::new(vault_dir.path().to_path_buf());
        let rec = vault.quarantine_file(&suspect, "Test_Threat").unwrap();
        assert!(!suspect.exists(), "Original file should be moved out");
        assert!(rec.encrypted_file.exists());

        // Ensure ciphertext does not contain plaintext
        let enc_blob = fs::read(&rec.encrypted_file).unwrap();
        assert_ne!(&enc_blob[12..], original_bytes);

        let restored = vault.restore_file(&rec.id).unwrap();
        assert_eq!(restored, rec.original_path);
        assert_eq!(fs::read(&restored).unwrap(), original_bytes);
        assert!(vault.list().is_empty());
    }
}
