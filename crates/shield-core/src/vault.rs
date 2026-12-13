use crate::models::{BreachCheckResult, VaultEntry, VaultStatus};
use argon2::Argon2;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use chrono::Utc;
use rand::Rng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha1::{Digest as Sha1Digest, Sha1};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;
use zeroize::Zeroize;

#[derive(Debug, Serialize, Deserialize)]
struct EncryptedVaultFile {
    version: u8,
    salt_b64: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

/// Zero-knowledge local Password Vault using Argon2id KDF + ChaCha20-Poly1305.
pub struct PasswordVault {
    vault_path: PathBuf,
    derived_key: Option<[u8; 32]>,
    salt: Option<[u8; 16]>,
    entries: Vec<VaultEntry>,
}

impl PasswordVault {
    pub fn new(vault_path: PathBuf) -> Self {
        Self {
            vault_path,
            derived_key: None,
            salt: None,
            entries: Vec::new(),
        }
    }

    pub fn default_location() -> Self {
        let p = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("OjanShield")
            .join("password_vault.enc");
        Self::new(p)
    }

    pub fn status(&self) -> VaultStatus {
        VaultStatus {
            initialized: self.vault_path.exists(),
            unlocked: self.derived_key.is_some(),
            entry_count: self.entries.len(),
            vault_path: self.vault_path.clone(),
        }
    }

    fn derive_key(master_password: &str, salt: &[u8; 16]) -> Result<[u8; 32], String> {
        let mut key = [0u8; 32];
        Argon2::default()
            .hash_password_into(master_password.as_bytes(), salt, &mut key)
            .map_err(|e| format!("Argon2 KDF gagal: {}", e))?;
        Ok(key)
    }

    pub fn init_or_unlock(&mut self, master_password: &str) -> Result<VaultStatus, String> {
        if master_password.len() < 8 {
            return Err("Master password minimal 8 karakter.".to_string());
        }

        if !self.vault_path.exists() {
            let mut salt = [0u8; 16];
            rand::thread_rng().fill_bytes(&mut salt);
            let key = Self::derive_key(master_password, &salt)?;
            self.derived_key = Some(key);
            self.salt = Some(salt);
            self.entries = Vec::new();
            self.persist()?;
            return Ok(self.status());
        }

        let raw = fs::read_to_string(&self.vault_path).map_err(|e| e.to_string())?;
        let enc: EncryptedVaultFile = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let salt_vec = B64.decode(enc.salt_b64).map_err(|e| e.to_string())?;
        let nonce_vec = B64.decode(enc.nonce_b64).map_err(|e| e.to_string())?;
        let ciphertext = B64.decode(enc.ciphertext_b64).map_err(|e| e.to_string())?;

        if salt_vec.len() != 16 || nonce_vec.len() != 12 {
            return Err("Format file brankas tidak valid.".to_string());
        }
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&salt_vec);

        let key = Self::derive_key(master_password, &salt)?;
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce_vec), ciphertext.as_ref())
            .map_err(|_| "Master password salah atau file brankas korup.".to_string())?;

        let entries: Vec<VaultEntry> =
            serde_json::from_slice(&plaintext).map_err(|e| e.to_string())?;

        self.derived_key = Some(key);
        self.salt = Some(salt);
        self.entries = entries;
        Ok(self.status())
    }

    pub fn lock(&mut self) {
        if let Some(mut k) = self.derived_key.take() {
            k.zeroize();
        }
        self.entries.clear();
    }

    pub fn list_entries(&self) -> Result<Vec<VaultEntry>, String> {
        if self.derived_key.is_none() {
            return Err("Brankas terkunci. Buka terlebih dahulu dengan Master Password.".to_string());
        }
        Ok(self.entries.clone())
    }

    pub fn add_entry(
        &mut self,
        title: String,
        username: String,
        password: String,
        url: String,
        notes: String,
    ) -> Result<VaultEntry, String> {
        if self.derived_key.is_none() {
            return Err("Brankas terkunci.".to_string());
        }
        let entry = VaultEntry {
            id: Uuid::new_v4().to_string(),
            title,
            username,
            password,
            url,
            notes,
            updated_at: Utc::now(),
        };
        self.entries.push(entry.clone());
        self.persist()?;
        Ok(entry)
    }

    pub fn delete_entry(&mut self, id: &str) -> Result<(), String> {
        if self.derived_key.is_none() {
            return Err("Brankas terkunci.".to_string());
        }
        self.entries.retain(|e| e.id != id);
        self.persist()
    }

    fn persist(&self) -> Result<(), String> {
        let key = self.derived_key.ok_or("Brankas terkunci")?;
        let salt = self.salt.ok_or("Salt tidak tersedia")?;

        if let Some(parent) = self.vault_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }

        let plaintext = serde_json::to_vec(&self.entries).map_err(|e| e.to_string())?;
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);

        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
            .map_err(|_| "Gagal mengenkripsi brankas".to_string())?;

        let enc = EncryptedVaultFile {
            version: 1,
            salt_b64: B64.encode(salt),
            nonce_b64: B64.encode(nonce_bytes),
            ciphertext_b64: B64.encode(ciphertext),
        };

        let json = serde_json::to_string_pretty(&enc).map_err(|e| e.to_string())?;
        fs::write(&self.vault_path, json).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.vault_path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

/// Cryptographically secure random password generator.
pub fn generate_strong_password(length: usize, include_symbols: bool) -> String {
    let len = length.clamp(12, 64);
    let charset: &[u8] = if include_symbols {
        b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_=+"
    } else {
        b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"
    };
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| {
            let idx = rng.gen_range(0..charset.len());
            charset[idx] as char
        })
        .collect()
}

/// Privacy-preserving k-anonymity password breach check via HaveIBeenPwned Range API.
/// Only sends the first 5 uppercase hex chars of the SHA-1 hash — never sends the password itself.
pub async fn check_password_breach_k_anonymity(password: &str) -> Result<BreachCheckResult, String> {
    let mut hasher = Sha1::new();
    hasher.update(password.as_bytes());
    let full_hash = hex::encode_upper(hasher.finalize());
    let prefix = &full_hash[..5];
    let suffix = &full_hash[5..];

    let url = format!("https://api.pwnedpasswords.com/range/{}", prefix);
    let client = reqwest::Client::builder()
        .user_agent("OjanShield-macOS/0.1.0")
        .build()
        .map_err(|e| e.to_string())?;

    let body = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Gagal menghubungi HIBP Range API: {}", e))?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    let mut breach_count = 0u64;
    for line in body.lines() {
        if let Some((hash_suffix, count_str)) = line.split_once(':') {
            if hash_suffix.trim().eq_ignore_ascii_case(suffix) {
                breach_count = count_str.trim().parse().unwrap_or(1);
                break;
            }
        }
    }

    Ok(BreachCheckResult {
        checked_prefix: prefix.to_string(),
        pwned: breach_count > 0,
        breach_count,
        note: if breach_count > 0 {
            format!(
                "Password ini pernah bocor {} kali dalam kebocoran data publik! Segera ganti.",
                breach_count
            )
        } else {
            "Tidak ditemukan pada database kebocoran password publik (via k-anonymity SHA-1 prefix).".to_string()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn vault_encrypts_unlocks_and_rejects_wrong_password() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("vault.enc");

        let mut v = PasswordVault::new(path.clone());
        v.init_or_unlock("SuperSecretMaster123!").unwrap();
        v.add_entry(
            "GitHub".into(),
            "takamanu".into(),
            "s3cr3t!".into(),
            "https://github.com".into(),
            "work".into(),
        )
        .unwrap();
        v.lock();
        assert!(v.list_entries().is_err());

        // Wrong password must fail
        let mut v2 = PasswordVault::new(path.clone());
        assert!(v2.init_or_unlock("WrongPassword999!").is_err());

        // Correct password decrypts entries
        v2.init_or_unlock("SuperSecretMaster123!").unwrap();
        let entries = v2.list_entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "GitHub");
    }
}
