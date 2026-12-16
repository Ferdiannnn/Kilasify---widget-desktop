# Kilasify

Kilasify adalah widget desktop untuk Windows 10 (versi 2004 atau lebih baru) dan Windows 11. Widget tampil di atas jendela desktop biasa. Saat pertama dijalankan, posisinya ada di tengah atas layar utama.

## Instal di Windows x64

Salin baris ini ke PowerShell atau CMD.

```text
powershell.exe -NoProfile -Command "& ([ScriptBlock]::Create((Invoke-RestMethod 'https://raw.githubusercontent.com/Ferdiannnn/Kilasify---widget-desktop/main/install.ps1')))"
```

Installer mengambil `Kilasify.exe` dari rilis stabil terbaru, memeriksa checksum yang diberikan GitHub, lalu memasangnya ke `%LOCALAPPDATA%\Programs\Kilasify` tanpa akses admin. Kilasify muncul di Start Menu dan terbuka otomatis saat kamu masuk Windows. Untuk memperbarui, tutup widget lewat tray dan jalankan perintah yang sama.

Untuk mematikan buka otomatis, nonaktifkan Kilasify dari **Settings > Apps > Startup** atau hapus pintasan `Kilasify.lnk` di folder `shell:startup`. [Panduan Startup Windows](https://support.microsoft.com/en-gb/windows/experience/startup-boot/configure-startup-applications-in-windows)

### Beralih dari Sela

Tutup Sela lewat tray, lalu jalankan installer terbaru. Installer mengganti pintasan Sela di Start Menu dan Startup dengan pintasan Kilasify. Saat pertama kali dibuka, Kilasify menyalin posisi widget, pengaturan lirik otomatis, dan lirik impor dari profil Sela ke `%LOCALAPPDATA%\Kilasify`.

## Cara pakai

1. Buka **Kilasify** dari Start Menu atau jalankan `Kilasify.exe`. Geser bagian jam atau pegangan kecil di atas widget untuk memindahkannya. Posisi terakhir akan dipakai saat Kilasify dibuka kembali.
2. Putar lagu di aplikasi desktop Spotify. Kilasify membaca sesi media Windows, lalu menampilkan judul, artis, dan sampul yang dikirim Spotify.
3. Jika lirik bertanda waktu tersedia, baris yang sedang dinyanyikan muncul otomatis di bawah jam. Warna hijau bergerak mengikuti posisi putar. Kilasify memakai penanda waktu per kata dari LRCLIB atau Enhanced LRC jika tersedia. Untuk LRC biasa, waktu sorotan kata diperkirakan dari penanda waktu baris. Klik panah untuk melihat baris berikutnya dan tombol pemutaran. Jika posisi putar atau penanda waktu belum tersedia, lirik bisa dibaca dan digulir di panel.
4. Gunakan **Impor .lrc** untuk memakai file lirik pilihan sendiri. Lirik yang diimpor disimpan per lagu dan tampil lebih dulu ketika lagu itu diputar lagi.

Jika lirik terasa terlambat atau terlalu cepat, buka **⋯ → Sinkronisasi lirik**. Pilih **Majukan lirik** atau **Mundurkan lirik** dalam langkah 0,1 detik. Kilasify mengingat penyesuaian untuk lagu itu.

Menu **⋯** dan ikon Kilasify di tray Windows menyediakan opsi untuk mengembalikan posisi ke tengah atas, menyembunyikan, dan menutup widget. Klik ikon tray untuk menampilkan widget kembali.

Pencarian otomatis aktif saat widget terlihat. Kilasify mengirim judul, artis, serta album dan durasi yang tersedia ke LRCLIB untuk mencari versi lagu yang sesuai. Hasil pencarian diingat selama Kilasify berjalan. Untuk mematikan pencarian, hapus centang **Lirik otomatis (LRCLIB)** di menu **⋯**. [Dokumentasi LRCLIB](https://lrclib.net/docs)

Sinkronisasi memakai posisi putar dari aplikasi Spotify Desktop melalui sesi media Windows. Jika Spotify tidak mengirim posisi, Kilasify tetap menampilkan lirik yang tersedia sebagai teks di panel. [Dokumentasi sesi media Windows](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessiontimelineproperties)

## Build dan pengembangan

Gunakan Rust dengan toolchain `x86_64-pc-windows-msvc`, Visual Studio Build Tools dengan beban kerja **Desktop development with C++**, dan Windows SDK.

```powershell
cargo run --locked --release
```

Untuk membuat executable Windows x64 dan menjalankan pengujian, gunakan perintah berikut dari root repositori.

```powershell
cargo build --locked --release
cargo test --locked
```

Untuk mendistribusikan build, unggah `target/release/Kilasify.exe` sebagai aset dengan nama **Kilasify.exe** di rilis GitHub. Publikasikan sebagai rilis stabil agar installer bisa menemukannya.

Tampilan widget ada di `src/widget/`, integrasi sesi media Windows di `src/media.rs`, dan pengolahan lirik di `src/lyrics/`. Versi Rust membaca posisi, pengaturan, dan lirik yang tersimpan di `%LOCALAPPDATA%\Kilasify`.

Atur variabel lingkungan `KILASIFY_LRCLIB_CONTACT` saat build untuk menyertakan alamat kontak atau halaman proyek pada identitas klien LRCLIB.
