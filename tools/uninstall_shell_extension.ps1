$ErrorActionPreference = "Stop"

$extensions = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::OrdinalIgnoreCase)
foreach ($ext in @(".mp4", ".mkv", ".avi", ".ts", ".wmv", ".flv", ".mov", ".iso", ".m2ts", ".cbz", ".cbr")) {
    [void]$extensions.Add($ext)
}

$configPath = Join-Path $env:APPDATA "FolderFileRenamer\config.json"
if (Test-Path $configPath) {
    try {
        $cfg = Get-Content -LiteralPath $configPath -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($ext in $cfg.file_extensions) {
            $norm = $ext.ToString().Trim().ToLowerInvariant()
            if ($norm -like ".*") {
                [void]$extensions.Add($norm)
            }
        }
    } catch {
    }
}

foreach ($ext in $extensions) {
    $key = "HKCU:\Software\Classes\SystemFileAssociations\$ext\shell\FolderFileRenamer"
    if (Test-Path $key) {
        Remove-Item -LiteralPath $key -Recurse -Force
    }
}

Write-Host "Removed Folder File Renamer context menu."
