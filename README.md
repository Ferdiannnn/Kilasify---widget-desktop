# Sela

Sela adalah widget desktop untuk Windows 10 (versi 2004 atau lebih baru) dan Windows 11. Widget tampil di atas jendela desktop biasa. Saat pertama dijalankan, posisinya ada di tengah atas layar utama.

## Instal di Windows x64

Salin baris ini ke PowerShell atau CMD.

```text
powershell.exe -NoProfile -Command "& ([ScriptBlock]::Create((Invoke-RestMethod 'https://raw.githubusercontent.com/Ferdiannnn/dynamicisland/main/install.ps1')))"
```

Installer mengambil `Sela.exe` dari rilis stabil terbaru, memeriksa checksum yang diberikan GitHub, lalu memasangnya ke `%LOCALAPPDATA%\Programs\Sela` tanpa akses admin. Sela muncul di Start Menu dan terbuka otomatis saat akun Windows yang memasangnya masuk. Untuk memperbarui, tutup Sela lewat tray dan jalankan perintah yang sama. Instalasi lama juga bisa menjalankan ulang perintah ini untuk menambahkan pintasan Startup. Jika file yang terpasang sudah sesuai dengan rilis terbaru, installer cukup menyiapkan pintasannya. Pengaturan dan file lirik tetap tersimpan di profil pengguna.

Untuk mematikan buka otomatis, nonaktifkan Sela dari **Settings > Apps > Startup** atau hapus pintasan `Sela.lnk` di folder `shell:startup`. [Panduan Startup Windows](https://support.microsoft.com/en-gb/windows/experience/startup-boot/configure-startup-applications-in-windows)

Perintah online tersedia setelah `install.ps1` ada di cabang `main` dan `Sela.exe` diunggah sebagai aset [GitHub Release](https://github.com/Ferdiannnn/dynamicisland/releases). Dari salinan proyek, executable hasil build juga bisa dipasang langsung dengan perintah berikut di PowerShell atau CMD.

```text
powershell.exe -NoProfile -Command "& ([ScriptBlock]::Create((Get-Content -Raw -LiteralPath '.\install.ps1'))) -SourceExe '.\bin\publish\win-x64\Sela.exe'"
```

## Cara pakai

1. Buka **Sela** dari Start Menu atau jalankan `Sela.exe`. Geser bagian jam atau pegangan kecil di atas widget untuk memindahkannya. Posisi terakhir akan dipakai saat Sela dibuka kembali.
2. Putar lagu di aplikasi desktop Spotify. Sela membaca sesi media Windows, lalu menampilkan judul, artis, dan sampul yang dikirim Spotify.
3. Jika lirik bertanda waktu tersedia, baris yang sedang dinyanyikan muncul otomatis di bawah jam. Warna hijau bergerak mengikuti posisi putar. Sela memakai penanda waktu per kata dari LRCLIB atau Enhanced LRC jika tersedia. Untuk LRC biasa, waktu sorotan kata diperkirakan dari penanda waktu baris. Klik panah untuk melihat baris berikutnya dan tombol pemutaran. Jika posisi putar atau penanda waktu belum tersedia, lirik bisa dibaca dan digulir di panel.
4. Gunakan **Impor .lrc** untuk memakai file lirik pilihan sendiri. Lirik yang diimpor disimpan per lagu dan tampil lebih dulu ketika lagu itu diputar lagi.

Menu **⋯** dan ikon Sela di tray Windows menyediakan opsi untuk mengembalikan posisi ke tengah atas, menyembunyikan, dan menutup widget. Klik ikon tray untuk menampilkan widget kembali.

Pencarian otomatis aktif saat widget terlihat. Sela mengirim judul, artis, serta album dan durasi yang tersedia ke LRCLIB untuk mencari versi lagu yang sesuai. Hasil pencarian diingat selama Sela berjalan. Untuk mematikan pencarian, hapus centang **Lirik otomatis (LRCLIB)** di menu **⋯**. [Dokumentasi LRCLIB](https://lrclib.net/docs)

Sinkronisasi memakai posisi putar dari aplikasi Spotify Desktop melalui sesi media Windows. Jika Spotify tidak mengirim posisi, Sela tetap menampilkan lirik yang tersedia sebagai teks di panel. [Dokumentasi sesi media Windows](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessiontimelineproperties)

## Build dan pengembangan

Gunakan .NET 10 SDK di Windows.

```powershell
dotnet run --project Sela.csproj
```

Perintah berikut membuat satu executable mandiri untuk Windows x64.

```powershell
dotnet publish Sela.csproj -c Release -r win-x64 --self-contained -o bin/publish/win-x64 -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:EnableCompressionInSingleFile=true -p:DebugType=None
```

Untuk mendistribusikan build, unggah `bin/publish/win-x64/Sela.exe` sebagai aset dengan nama **Sela.exe** di rilis GitHub. Publikasikan sebagai rilis stabil agar installer bisa menemukannya.

`MainWindow.xaml` berisi tata letak widget. Panel informasi baru bisa ditambahkan sebagai WPF `UserControl`. Integrasi sesi media Windows ada di `Media/`, pembacaan format lirik di `Lyrics/`, dan penyimpanan posisi serta file lirik di `Storage/`. Data pengguna tersimpan di `%LOCALAPPDATA%\Sela`.

Jika Sela diterbitkan dengan halaman proyek atau alamat kontak, set properti build `LrclibContact` untuk menyertakannya dalam identitas klien LRCLIB.
