param(
    [string]$AppPath = ""
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $AppPath) {
    $AppPath = Join-Path $repoRoot "rust\target\release\FolderFileRenamer.exe"
}
if (-not (Test-Path $AppPath)) {
    throw "FolderFileRenamer.exe not found at $AppPath. Build it first (see README) or pass -AppPath."
}

$defaultExtensions = @(".mp4", ".mkv", ".avi", ".ts", ".wmv", ".flv", ".mov", ".iso", ".m2ts", ".cbz", ".cbr")
$extensions = $defaultExtensions
$configPath = Join-Path $env:APPDATA "FolderFileRenamer\config.json"
if (Test-Path $configPath) {
    try {
        $cfg = Get-Content -LiteralPath $configPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($cfg.file_extensions -and $cfg.file_extensions.Count -gt 0) {
            $extensions = @($cfg.file_extensions | ForEach-Object { $_.ToString().Trim().ToLowerInvariant() } | Where-Object { $_ -like ".*" } | Select-Object -Unique)
        }
    } catch {
        $extensions = $defaultExtensions
    }
}

foreach ($ext in $extensions) {
    $key = "HKCU:\Software\Classes\SystemFileAssociations\$ext\shell\FolderFileRenamer"
    New-Item -Path $key -Force | Out-Null
    New-ItemProperty -Path $key -Name "MUIVerb" -Value "Rename Japanese filename to English" -PropertyType String -Force | Out-Null
    New-ItemProperty -Path $key -Name "Icon" -Value $AppPath -PropertyType String -Force | Out-Null
    New-ItemProperty -Path $key -Name "MultiSelectModel" -Value "Player" -PropertyType String -Force | Out-Null
    New-Item -Path "$key\command" -Force | Out-Null
    $command = "`"$AppPath`" --shell-rename `"%1`""
    Set-Item -Path "$key\command" -Value $command
}

Write-Host "Installed Folder File Renamer context menu for $($extensions.Count) file type(s)."
