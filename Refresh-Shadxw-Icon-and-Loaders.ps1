$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

Write-Host ''
Write-Host '  SHADXW 0.5.5  |  ICON + LOADER UPDATE' -ForegroundColor White
Write-Host '  -------------------------------------' -ForegroundColor DarkGray

$running = Get-Process -Name 'shadxw' -ErrorAction SilentlyContinue
if ($running) {
    Write-Host '[Shadxw] Bitte zuerst alle laufenden Shadxw-Fenster schließen.' -ForegroundColor Yellow
    Read-Host 'Drücke ENTER, nachdem Shadxw geschlossen wurde'
    $running = Get-Process -Name 'shadxw' -ErrorAction SilentlyContinue
    if ($running) { throw 'Shadxw läuft noch. Schließe die Anwendung und starte dieses Skript erneut.' }
}

if (-not (Test-Path '.\src-tauri\icons\icon.ico')) {
    throw 'src-tauri\icons\icon.ico fehlt. Entpacke den Patch im Projektordner neben package.json.'
}

Write-Host '[Shadxw] Entferne nur den alten Shadxw-Build, nicht die Cargo-Abhängigkeiten ...' -ForegroundColor Cyan
& cargo clean --manifest-path '.\src-tauri\Cargo.toml' -p shadxw
if ($LASTEXITCODE -ne 0) { throw "cargo clean ist mit Exitcode $LASTEXITCODE fehlgeschlagen." }

Write-Host '[Shadxw] Aktualisiere den Windows-Symbolcache ...' -ForegroundColor Cyan
try { & "$env:WINDIR\System32\ie4uinit.exe" -show | Out-Null } catch { }

Write-Host '[Shadxw] Starte den aktualisierten Launcher. node_modules und Cargo-Dependencies bleiben erhalten.' -ForegroundColor Green
& '.\Start-Shadxw-Debug.cmd'
if ($LASTEXITCODE -ne 0) { throw "Shadxw wurde mit Exitcode $LASTEXITCODE beendet." }
