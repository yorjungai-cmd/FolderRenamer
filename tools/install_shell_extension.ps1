param(
    [string]$AppPath = ""
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $AppPath) {
    $rustExe = Join-Path $repoRoot "rust\target\release\FolderFileRenamer.exe"
    $rustRoot = Join-Path $repoRoot "rust"
    $rustSourceNewest = if (Test-Path $rustRoot) {
        Get-ChildItem -Path $rustRoot -Include *.rs,*.ts,*.tsx,*.toml -Recurse |
            Where-Object { $_.FullName -notmatch "\\(target|node_modules|dist)\\?" } |
            Sort-Object LastWriteTime -Descending |
            Select-Object -First 1
    } else { $null }

    $exe = Join-Path $repoRoot "dist\FolderFileRenamer.exe"
    $mainPy = Join-Path $repoRoot "main.py"
    $sourceNewest = Get-ChildItem -Path $repoRoot -Include *.py -Recurse |
        Where-Object { $_.FullName -notmatch "\\(build|dist|folder_file_renamer\.egg-info|graphify-out|__pycache__|rust)\\?" } |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1

    if ((Test-Path $rustExe) -and ((-not $rustSourceNewest) -or ((Get-Item $rustExe).LastWriteTime -ge $rustSourceNewest.LastWriteTime))) {
        $AppPath = $rustExe
    } elseif ((Test-Path $exe) -and $sourceNewest -and ((Get-Item $exe).LastWriteTime -ge $sourceNewest.LastWriteTime)) {
        $AppPath = $exe
    } else {
        $AppPath = $mainPy
    }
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

$isPythonScript = [IO.Path]::GetExtension($AppPath).ToLowerInvariant() -eq ".py"
$iconPath = if ($isPythonScript) { Join-Path $repoRoot "resources\icon.ico" } else { $AppPath }

foreach ($ext in $extensions) {
    $key = "HKCU:\Software\Classes\SystemFileAssociations\$ext\shell\FolderFileRenamer"
    New-Item -Path $key -Force | Out-Null
    New-ItemProperty -Path $key -Name "MUIVerb" -Value "Rename Japanese filename to English" -PropertyType String -Force | Out-Null
    if (Test-Path $iconPath) {
        New-ItemProperty -Path $key -Name "Icon" -Value $iconPath -PropertyType String -Force | Out-Null
    }
    New-ItemProperty -Path $key -Name "MultiSelectModel" -Value "Player" -PropertyType String -Force | Out-Null
    New-Item -Path "$key\command" -Force | Out-Null
    if ($isPythonScript) {
        $command = "pyw `"$AppPath`" --shell-rename `"%1`""
    } else {
        $command = "`"$AppPath`" --shell-rename `"%1`""
    }
    Set-Item -Path "$key\command" -Value $command
}

Write-Host "Installed Folder File Renamer context menu for $($extensions.Count) file type(s)."
