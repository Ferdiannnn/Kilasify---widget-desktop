[CmdletBinding()]
param(
    [string]$SourceExe,
    [string]$InstallDirectory = (Join-Path $env:LOCALAPPDATA 'Programs\Kilasify'),
    [string]$ShortcutDirectory = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs),
    [string]$StartupDirectory = [Environment]::GetFolderPath([Environment+SpecialFolder]::Startup, [Environment+SpecialFolderOption]::DoNotVerify)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

function Get-Sha256([string]$Path) {
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try {
        $stream = [IO.File]::OpenRead($Path)
        try {
            [BitConverter]::ToString($algorithm.ComputeHash($stream)).Replace('-', '')
        } finally {
            $stream.Dispose()
        }
    } finally {
        $algorithm.Dispose()
    }
}

if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'Installer Kilasify ini memerlukan Windows x64.'
}

$repository = 'Ferdiannnn/Kilasify---widget-desktop'
$executableName = 'Kilasify.exe'
$assetUri = $null

if ($SourceExe) {
    $source = Get-Item -LiteralPath $SourceExe
    if ($source.PSIsContainer) {
        throw 'Tentukan file Kilasify.exe untuk parameter SourceExe.'
    }
    $sourcePath = $source.FullName
    $expectedHash = Get-Sha256 $sourcePath
} else {
    $headers = @{ Accept = 'application/vnd.github+json' }
    try {
        $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repository/releases/latest" `
            -Headers $headers -UserAgent 'KilasifyInstaller' -TimeoutSec 30
    } catch {
        $response = $_.Exception.PSObject.Properties['Response']
        if ($null -ne $response -and $null -ne $response.Value -and [int]$response.Value.StatusCode -eq 404) {
            throw "Belum ada rilis stabil Kilasify yang bisa diunduh. Buka https://github.com/$repository/releases."
        }
        throw
    }

    $asset = $release.assets | Where-Object { $_.name -ceq $executableName -and $_.state -eq 'uploaded' } | Select-Object -First 1
    if ($null -eq $asset) {
        throw "Rilis $($release.tag_name) belum memiliki aset Kilasify.exe. Buka https://github.com/$repository/releases."
    }

    $digest = $asset.PSObject.Properties['digest']
    if ($null -eq $digest -or $digest.Value -notmatch '^sha256:([0-9a-f]{64})$') {
        throw 'GitHub belum menyediakan checksum SHA-256 untuk Kilasify.exe. Coba lagi setelah aset rilis selesai diproses.'
    }
    $expectedHash = $Matches[1]
    $tag = [Uri]::EscapeDataString($release.tag_name)
    $assetUri = "https://github.com/$repository/releases/download/$tag/$executableName"
}

$installPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($InstallDirectory)
$target = Join-Path $installPath $executableName
$installed = Test-Path -LiteralPath $target -PathType Leaf
if ($installed -and [Diagnostics.FileVersionInfo]::GetVersionInfo($target).ProductName -ne 'Kilasify') {
    throw 'Folder tujuan sudah berisi file Kilasify.exe milik aplikasi lain. Pilih folder pemasangan lain.'
}

if (!$installed -or (Get-Sha256 $target) -ne $expectedHash) {
    [void][IO.Directory]::CreateDirectory($installPath)
    $staged = Join-Path $installPath ('.kilasify-' + [Guid]::NewGuid().ToString('N') + '.tmp')
    try {
        if ($assetUri) {
            Write-Host "Mengunduh Kilasify $($release.tag_name) dari GitHub..."
            Invoke-WebRequest -UseBasicParsing -Uri $assetUri -UserAgent 'KilasifyInstaller' -TimeoutSec 300 -OutFile $staged
        } else {
            Copy-Item -LiteralPath $sourcePath -Destination $staged
        }

        if ((Get-Sha256 $staged) -ne $expectedHash) {
            throw 'Checksum Kilasify.exe tidak cocok. Jalankan kembali installer untuk mengunduh ulang.'
        }
        if ([Diagnostics.FileVersionInfo]::GetVersionInfo($staged).ProductName -ne 'Kilasify') {
            throw 'File yang dipilih bukan executable Kilasify.'
        }

        if ($installed) {
            try {
                [IO.File]::Replace($staged, $target, [NullString]::Value)
            } catch {
                throw "Kilasify.exe gagal diperbarui. Jika Kilasify masih berjalan, tutup lewat ikon tray lalu coba lagi. $($_.Exception.Message)"
            }
        } else {
            [IO.File]::Move($staged, $target)
        }
    } finally {
        [IO.File]::Delete($staged)
    }
}

$shell = New-Object -ComObject WScript.Shell
$legacyExecutable = Join-Path $env:LOCALAPPDATA 'Programs\Sela\Sela.exe'
foreach ($directory in @($ShortcutDirectory, $StartupDirectory)) {
    $shortcutPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($directory)
    [void][IO.Directory]::CreateDirectory($shortcutPath)
    $shortcut = $shell.CreateShortcut((Join-Path $shortcutPath 'Kilasify.lnk'))
    $shortcut.TargetPath = $target
    $shortcut.WorkingDirectory = $installPath
    $shortcut.Description = 'Kilasify - widget desktop Windows'
    $shortcut.Save()

    $legacyShortcut = Join-Path $shortcutPath 'Sela.lnk'
    if (Test-Path -LiteralPath $legacyShortcut -PathType Leaf) {
        $legacyTarget = $shell.CreateShortcut($legacyShortcut).TargetPath
        if ($legacyTarget -eq $legacyExecutable -or
            ([IO.Path]::GetFileName($legacyTarget) -eq 'Sela.exe' -and [IO.File]::Exists($legacyTarget) -and
                [Diagnostics.FileVersionInfo]::GetVersionInfo($legacyTarget).ProductName -eq 'Sela')) {
            Remove-Item -LiteralPath $legacyShortcut
        }
    }
}

$version = [Diagnostics.FileVersionInfo]::GetVersionInfo($target).ProductVersion
Write-Host "Kilasify $version terpasang. Buka dari Start Menu. Kilasify juga akan terbuka otomatis saat kamu masuk Windows."
