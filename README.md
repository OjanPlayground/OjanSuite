# OjanSuite

Satu app macOS (Tauri v2 + Vue 3) yang menggabungkan lima alat lokal: **Cleaner**, **Shield**, **PDF**, **Release**, **Workspace**. Semua berjalan di Mac ini — tanpa akun, tanpa telemetri.

## Struktur

| Path | Asal | Isi |
|---|---|---|
| `crates/cleaner-core` | OjanCleaner `crates/ojan-core` | audit disk, dry-run, Trash, perintah maintenance allowlist |
| `crates/shield-core` | OjanShield `crates/shield-core` | malware scan, postur, Ransomware Guard, karantina terenkripsi, vault Argon2id, shredder |
| `crates/pdf-engine` | OjanPDF `crates/core-engine` | PDFium (`vendor/pdfium`), edit, split/merge, DOCX, OCR |
| `crates/release-core` | OjanRelease `src-tauri/src` | katalog .apk/.aab/.ipa, ikon, upload Play/TestFlight |
| `crates/workspace-core` | OjanWorkspace `src-tauri/src` | status Git read-only, readiness toolchain, port |
| `src-tauri` | baru | shell Tauri: state per modul, IPC `cleaner_*` `shield_*` `pdf_*` `release_*` `workspace_*` `shared_*`, protokol `pdfpage://` |
| `src` | baru + OjanPDF `apps/web/src` | Vue 3 + Pinia + Tailwind v4, desain dark-only |

Event dari backend juga ber-namespace: `cleaner:scan_progress`, `cleaner:maintenance_log`, `shield:scan_progress`, `shield:ransomware_alert`, `pdf:job`, `release:scan_progress`, `release:scan_done`, `release:upload_progress`, `release:upload_done`.

## Jalankan

```bash
npm install
npm run tauri dev
```

## Test & build

```bash
cargo test --workspace
npm run build
npm run tauri build -- --bundles dmg
```

DMG: `target/release/bundle/dmg/OjanSuite_0.1.0_aarch64.dmg`. Ditandatangani ad-hoc (`signingIdentity: "-"`); untuk distribusi di luar Mac ini perlu Developer ID + notarisasi.

## Data

Preferensi, katalog Release, dan pengaturan Workspace disimpan di `~/Library/Application Support/com.ojan.ojansuite/`. Kredensial upload ada di Keychain. Vault dan karantina Shield memakai lokasi bawaan shield-core.
