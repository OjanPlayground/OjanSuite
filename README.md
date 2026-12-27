# OjanSuite

Satu app macOS (Tauri v2 + Vue 3) yang menggabungkan enam alat lokal: **Cleaner**, **Shield**, **PDF**, **Release**, **Workspace**, dan **Resources**. Semua berjalan di Mac ini — tanpa akun, tanpa telemetri.

## Struktur

| Path | Asal | Isi |
|---|---|---|
| `crates/cleaner-core` | OjanCleaner `crates/ojan-core` | audit disk, dry-run, Trash, perintah maintenance allowlist |
| `crates/shield-core` | OjanShield `crates/shield-core` | malware scan, postur, Ransomware Guard, karantina terenkripsi, vault Argon2id, shredder |
| `crates/pdf-engine` | OjanPDF `crates/core-engine` | PDFium (`vendor/pdfium`), edit, split/merge, DOCX, OCR |
| `crates/release-core` | OjanRelease `src-tauri/src` | katalog .apk/.aab/.ipa, ikon, upload Play/TestFlight |
| `crates/workspace-core` | OjanWorkspace `src-tauri/src` | status Git read-only, readiness toolchain, port |
| `crates/resource-core` | OjanSuite | sampel CPU, RAM, swap, proses, dan aturan otomatisasi |
| `resources-macos` | OjanSuite | aplikasi menu bar AppKit dan integrasi autoscaler Colima |
| `src-tauri` | baru | shell Tauri: state per modul, IPC `cleaner_*` `shield_*` `pdf_*` `release_*` `workspace_*` `resources_*` `shared_*`, protokol `pdfpage://` |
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

## Resources (⌘7)

OjanMonitor mengumpulkan satu sampel setiap 60 detik saat Mac terjaga. Klik persentase CPU di menu bar untuk melihat ringkasan atau membuka Resources. Tombol Perbarui mengambil sampel baru di OjanSuite. Keluar dari monitor menghentikan pengambilan sampel latar belakang dan pemeriksaan simulator. Aturan Gradle dan layanan Colima berjalan terpisah.

- Sampel CPU memakai selisih penghitung Mach selama sekitar 750 ms. CPU sistem mencakup semua core, sedangkan 100% untuk grup aplikasi berarti satu core. Aktivitas di antara sampel bisa terlewat.
- RAM sistem dihitung dari memori internal setelah mengurangi halaman yang dapat dilepas, ditambah wired dan kompresi. Angka per grup merupakan jumlah physical footprint proses yang dapat dibaca. Karena memori bersama dan kompresi, jangan menjumlahkannya untuk menghitung RAM fisik. Grup Virtual Machine mencakup VM lain yang memakai framework yang sama.
- Data disimpan lokal di `~/Library/Application Support/com.ojan.ojansuite/resources/`. Hanya sampel terbaru memuat nama grup. Riwayat grafik 60 menit berisi angka agregat. Riwayat aturan disimpan hingga 40 catatan.
- Saat semua sakelar mati, dashboard hanya memantau. Pengaturan Gradle menambahkan blok bertanda OjanSuite di `~/.gradle/gradle.properties` untuk daemon baru. Jika sudah ada timeout manual, aplikasi menolak menimpanya. Pengaturan Simulator memerlukan Xcode dan memakai deteksi proses secara konservatif. Biarkan mati bila menjalankan pengujian tanpa pengawasan.
- Colima memakai LaunchAgent yang sudah ada dan profil Docker default Homebrew pada Apple Silicon. Sakelar mengatur penanda `~/Library/Application Support/ColimaScaler/monitor-only` yang dibaca scaler di folder itu. Salinan sumber yang mendukung penanda ada di `resources-macos/colima`. Jangan jalankan salinan kedua. Perubahan ukuran VM menghentikan semua container sebentar dan bisa mengganggu pekerjaan aktif.

### Build dan verifikasi lokal

Gunakan Xcode, Rust dan dependensi Cargo yang sudah diambil. Build aplikasi utama seperti di atas. Untuk helper, jalankan dari root proyek:

```bash
cargo test -p resource-core --release
(cd resources-macos/colima && python3 -B -m unittest)
resources-macos/build.sh
```

Hasil helper di `target/OjanMonitor.app`. Instal di `/Applications/OjanMonitor.app` bersama `/Applications/OjanSuite.app`. Berkas `resources-macos/com.ojan.resources.plist` dipasang di `~/Library/LaunchAgents/`. Untuk menonaktifkan peluncuran otomatis, jalankan `launchctl bootout "gui/$(id -u)/com.ojan.resources"`, lalu pindahkan plist dari LaunchAgents.
