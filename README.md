# Kosha - Multiple Clipboard (v2.3.0)

**By AndaruStudio** — [https://andarustudio.github.io](https://andarustudio.github.io)

Aplikasi clipboard manager Windows native yang ringan dengan **arsitektur Hybrid dalam 1 file portable** (`Kosha v2.3.0.exe`), ditulis dengan **Rust**:
- **Mode Background / System Tray (Win32 Murni):** Engine clipboard & global hotkey berjalan murni lewat Win32 API (`Arc<ClipboardSnapshot>` zero-copy, cache format ID, dan logging diagnostik asinkron) dengan konsumsi memori & CPU sangat rendah, tanpa notifikasi popup pengganggu.
- **Mode Dashboard UI (On-Demand DirectX 12 / wgpu):** Dibangun dengan **Rust** + `eframe`/`egui` (`wgpu` DirectX 12 DXGI Flip Model), tipografi **Segoe UI**, mendukung tema Terang & Gelap bebas *flicker* pada monitor *high-refresh* maupun laptop *hybrid GPU*, dan saat jendela ditutup (`X`) seluruh resource grafis langsung dilepas ke System Tray.

> **Filosofi Nama "Kosha":** Diambil dari bahasa Sanskerta yang berarti *perbendaharaan / wadah simpanan yang tertata* — menjaga seluruh salinan penting Anda tetap aman dan siap dipanggil kapan saja.

## Fitur Utama

1. **Multi-Format Clipboard Penuh, Smart Paste & Transformasi Teks**
   - Mendukung teks biasa, teks berformat (Word/HTML/Excel), gambar/screenshot (`CF_DIB`/`PNG`), file (`CF_HDROP`), hingga format aplikasi kustom secara mentah via Win32 `EnumClipboardFormats`.
   - **Smart Paste per Slot:** Setiap slot bisa diatur independen (`Ikuti Global`, `Teks Biasa Saja`, atau `Full Format`).
   - **Transformasi Teks & Kontrol Memori:** Opsi transformasi otomatis per slot (`Trim Spasi`, `1 Baris (PDF)`, `UPPER`, `lower`) maupun tombol transformasi cepat di editor, indikator ukuran data per slot + total RAM slot, dan batas memori maksimal per slot (bawaan `32 MB`).
   - Clipboard standar (`Ctrl + C` / `Ctrl + V`) tetap aman dan tidak terhapus oleh format tidak dikenal saat *restore*.

2. **Kompatibilitas Terminal & Remote Desktop (`Shift + Insert` + Delay Adaptif)**
   - Mendeteksi aplikasi terminal/RDP (`windowsterminal, cmd, powershell, pwsh, conhost, mintty, putty, mstsc, vmconnect, vmware`) untuk menempel dengan `Shift + Insert` dan jeda restore adaptif agar teks tetap tereksekusi mulus.

3. **Privasi & Keamanan**
   - **Auto-Clear Idle:** Mengosongkan otomatis seluruh isi slot setelah idle `X` menit.
   - **Pengecualian Aplikasi:** Melewati *Special Copy* secara otomatis saat aplikasi pengelola password aktif (bawaan: `keepass, keepassxc, bitwarden, 1password`).

4. **Mode Portable Sejati, Ekspor/Impor JSON & Indikator Ringan**
   - **Portable-First Config:** Bila `kosha-config.json` berada di samping `Kosha v2.3.0.exe` (atau folder dapat ditulisi), Kosha otomatis berjalan dalam **Mode Portable**; jika tidak, fallback ke `%APPDATA%\AndaruStudio\Kosha\kosha-config.json` (dapat dialihkan 1 klik di Pengaturan Program).
   - **Ekspor / Impor `.json`:** Backup dan pulihkan daftar slot serta pengaturan langsung via dialog file native Windows.
   - **Indikator Super Ringan (0% GPU Overlay):** Kedipan singkat ikon System Tray (~350 ms) dan suara beep halus opsional (nonaktif secara bawaan) saat Copy/Paste berhasil.

5. **Shortcut Fleksibel & Autostart Windows**
   - Bawaan awal:
     - **Special 1**: Copy `Ctrl + Shift + C` | Paste `Ctrl + Shift + V`
     - **Special 2**: Copy `Ctrl + Alt + C` | Paste `Ctrl + Alt + V`
   - Otomatis terdaftar saat startup (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\KoshaClipboardByAndaruStudio` atau Task Scheduler jika dijalankan sebagai Administrator).

## Lokasi Konfigurasi

Kosha menggunakan prioritas konfigurasi Portable-first dengan nama file konfigurasi unik (`kosha-config.json`):
1. `<Folder Kosha.exe>\kosha-config.json` (**Portable**, aktif otomatis bila `kosha-config.json` ada atau folder dapat ditulisi)
2. `%APPDATA%\AndaruStudio\Kosha\kosha-config.json` (**AppData Fallback**)

Konfigurasi dari versi sebelumnya (`%APPDATA%\KoshaByAndaruStudio\config.json`) dimigrasi otomatis dengan aman tanpa menimpa pengaturan lain.

## Cara Build

Pastikan Rust toolchain (`x86_64-pc-windows-gnu` atau `msvc`) sudah terpasang, lalu jalankan:

```powershell
.\build.ps1
```

Hasil executable standalone akan disalin ke `Kosha v2.3.0.exe` di folder utama proyek.

## Lisensi

Kode sumber proyek ini dirilis di bawah lisensi **[Apache License 2.0](LICENSE)** (`Apache-2.0`).

> **Catatan Merek:** Sesuai Pasal 6 Apache License 2.0, aset merek termasuk nama **Kosha**, ikon aplikasi (`assets/app-icon.png`), serta logo **AndaruStudio** (`assets/andarustudio-logo.png`) tetap menjadi hak cipta/merek **AndaruStudio** dan tidak diizinkan untuk dipakai sebagai identitas merek produk lain.
