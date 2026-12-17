# Kilasify

Kilasify is a desktop widget for Windows 10 (version 2004 or later) and Windows 11. It stays above regular desktop windows and opens at the top center of your primary screen on first launch.

## Install on Windows x64

Download `Kilasify.exe` from [GitHub Releases](https://github.com/Ferdiannnn/Kilasify---widget-desktop/releases/latest), save it in the folder where you want to keep it, and open it once. Kilasify creates a Startup shortcut for your Windows account on first launch and opens automatically the next time you sign in. Keep the executable in that folder so the shortcut can find it.

To install Kilasify in `%LOCALAPPDATA%\Programs\Kilasify` and add it to the Start menu, copy this line into PowerShell or Command Prompt.

```text
powershell.exe -NoProfile -Command "& ([ScriptBlock]::Create((Invoke-RestMethod 'https://raw.githubusercontent.com/Ferdiannnn/Kilasify---widget-desktop/main/install.ps1')))"
```

The installer downloads `Kilasify.exe` from the latest stable release, verifies it against the checksum provided by GitHub, and installs it in `%LOCALAPPDATA%\Programs\Kilasify` without administrator access. Kilasify appears in the Start menu and launches automatically when you sign in to Windows. To update it, quit Kilasify from its system tray menu and run the same command again.

To turn off automatic startup, disable Kilasify in **Settings > Apps > Startup** or delete the `Kilasify.lnk` shortcut from the `shell:startup` folder. [Windows startup guide](https://support.microsoft.com/en-gb/windows/experience/startup-boot/configure-startup-applications-in-windows)

### Migrate from Sela

Quit Sela from the system tray, then run the latest installer. The installer replaces the Sela shortcuts in the Start menu and Startup folder with Kilasify shortcuts. On first launch, Kilasify copies your widget position, automatic lyrics setting, and imported lyrics from your Sela profile to `%LOCALAPPDATA%\Kilasify`.

## Use Kilasify

1. Open **Kilasify** from the Start menu or run `Kilasify.exe`. Drag the clock or the small handle at the top to move the widget. Kilasify remembers its last position.
2. Play a song in the Spotify desktop app. Kilasify reads the Windows media session to display the title, artist, and artwork shared by Spotify.
   The widget background, playback accents, and karaoke highlight follow the dominant artwork color. Kilasify uses its green theme when artwork is unavailable.
3. When timed lyrics are available, the current line appears below the clock, with a green highlight that follows playback. Kilasify uses word-level timing from LRCLIB or Enhanced LRC when available. For standard LRC files, it estimates word timing from each line's timestamp. Click the arrow to see the next line and playback controls. You can read and scroll through the lyrics in the panel when the playback position or timestamps are unavailable.
4. Select **Import .lrc** (`Impor .lrc` in the app) to use your own lyrics file. Kilasify saves imported lyrics per song and gives them priority the next time the song plays.

If the lyrics are ahead of or behind the music, open **⋯ → Lyrics sync** (`Sinkronisasi lirik`). Advance (`Majukan lirik`) or delay (`Mundurkan lirik`) the lyrics in steps of 0.1 seconds. Kilasify remembers the adjustment for that song.

Use the **⋯** menu or the Kilasify system tray icon to reset the widget to the top center, hide it, or quit. Click the tray icon to show the widget again.

Open **Settings** (`Pengaturan...`) from the **⋯** menu or the system tray menu. Use **Show clock and date** (`Tampilkan jam dan tanggal`), **Show Spotify** (`Tampilkan Spotify`), and **Show lyrics** (`Tampilkan lirik`) to choose which sections appear. Changes are applied and saved immediately.

When enabled, automatic lyrics lookup runs while the widget is visible. Kilasify sends the title and artist, plus the album and duration when available, to LRCLIB to find the matching version of the song. Kilasify caches the results while it is running. To turn off lookup, clear **Automatic lyrics (LRCLIB)** (`Lirik otomatis (LRCLIB)`) in the **⋯** menu. [LRCLIB documentation](https://lrclib.net/docs)

Lyrics sync uses the playback position reported by Spotify Desktop through the Windows media session. If Spotify has yet to report a playback position, Kilasify displays any available lyrics as text in the panel. [Windows media session documentation](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessiontimelineproperties)

## Build and development

Use Rust with the `x86_64-pc-windows-msvc` toolchain, Visual Studio Build Tools with the **Desktop development with C++** workload, and the Windows SDK.

To build and launch Kilasify from source, run this command from the repository root.

```powershell
cargo run --locked --release
```

To build the Windows x64 executable and run tests, use these commands from the repository root.

```powershell
cargo build --locked --release
cargo test --locked
```

Running a local build can register that executable for Startup on first launch. To install a copy of your local release build and point the Startup shortcut to the installed copy, run this from the repository root.

```powershell
.\install.ps1 -SourceExe .\target\release\Kilasify.exe
```

To distribute the build, upload `target/release/Kilasify.exe` as a GitHub Release asset named **Kilasify.exe**. Publish it as a stable release so the installer can find it.

The widget interface is in `src/widget/`, Windows media session integration is in `src/media.rs`, and the lyrics code is in `src/lyrics.rs` and `src/lyrics/`. The Rust version reads your saved widget position, settings, and lyrics from `%LOCALAPPDATA%\Kilasify`.

Set the `KILASIFY_LRCLIB_CONTACT` environment variable at build time to include a contact address or project page in the LRCLIB client identifier.
