$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

foreach ($tool in @('node', 'npm', 'rustc', 'cargo')) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        throw "$tool fehlt. Installiere Node.js LTS und Rust stable, bevor du den Installer baust."
    }
}

if (-not (Test-Path 'node_modules')) {
    npm install
    if ($LASTEXITCODE -ne 0) { throw 'npm install ist fehlgeschlagen.' }
}

npm run tauri build
if ($LASTEXITCODE -ne 0) { throw 'Tauri-Build ist fehlgeschlagen. Siehe Fehlermeldung oben.' }

$installerDir = Join-Path $PSScriptRoot 'src-tauri\target\release\bundle\nsis'
if (Test-Path $installerDir) {
    Write-Host "Shadxw-Installer erstellt: $installerDir" -ForegroundColor Green
    Get-ChildItem $installerDir -Filter '*.exe' | Select-Object FullName, Length, LastWriteTime | Format-Table -AutoSize
} else {
    Write-Host 'Build erfolgreich, aber der erwartete NSIS-Ordner wurde nicht gefunden.' -ForegroundColor Yellow
}
