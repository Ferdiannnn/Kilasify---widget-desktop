# Sela

Sela adalah widget desktop untuk Windows 10 (versi 2004 atau lebih baru) dan Windows 11. Widget tampil di atas jendela desktop biasa. Saat pertama dijalankan, posisinya ada di tengah atas layar utama.

## Cara pakai

1. Jalankan `Sela.exe`. Geser bagian jam atau pegangan kecil di atas widget untuk memindahkannya. Posisi terakhir akan dipakai saat Sela dibuka kembali.
2. Putar lagu di aplikasi desktop Spotify. Sela membaca sesi media Windows, lalu menampilkan judul, artis, dan sampul yang dikirim Spotify.
3. Jika lirik bertanda waktu tersedia, baris yang sedang dinyanyikan muncul otomatis di bawah jam. Klik panah untuk melihat baris berikutnya dan tombol pemutaran. Jika Windows belum memberi posisi putar, atau LRCLIB hanya punya lirik tanpa penanda waktu, teks bisa dibaca dan digulir di panel.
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

`MainWindow.xaml` berisi tata letak widget. Panel informasi baru bisa ditambahkan sebagai WPF `UserControl`. Integrasi sesi media Windows ada di `Media/`, pembacaan format lirik di `Lyrics/`, dan penyimpanan posisi serta file lirik di `Storage/`. Data pengguna tersimpan di `%LOCALAPPDATA%\Sela`.

Jika Sela diterbitkan dengan halaman proyek atau alamat kontak, set properti build `LrclibContact` untuk menyertakannya dalam identitas klien LRCLIB.
