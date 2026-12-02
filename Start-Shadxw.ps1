$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$logDir = Join-Path $PSScriptRoot 'logs'
$logPath = Join-Path $logDir ("startup-{0}.log" -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
$transcriptStarted = $false
$startExitCode = 0

function Require-Command([string]$Name, [string]$InstallHint) {
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        throw "$Name wurde nicht gefunden. $InstallHint"
    }
}

try {
    New-Item -ItemType Directory -Force -Path $logDir | Out-Null
    try {
        Start-Transcript -Path $logPath -Force | Out-Null
        $transcriptStarted = $true
    } catch {
        Write-Host "[Shadxw] Hinweis: Das Startprotokoll konnte nicht initialisiert werden: $($_.Exception.Message)" -ForegroundColor Yellow
    }

    Write-Host ''
    Write-Host '  SHADXW 0.5.5  |  STARTUP DIAGNOSTICS' -ForegroundColor White
    Write-Host '  ------------------------------------' -ForegroundColor DarkGray

    Require-Command 'node' 'Installiere Node.js LTS: https://nodejs.org/'
    Require-Command 'npm' 'Installiere Node.js LTS; npm wird mitgeliefert.'
    Require-Command 'rustc' 'Installiere Rust über rustup: https://rustup.rs/'
    Require-Command 'cargo' 'Installiere Rust über rustup: https://rustup.rs/'

    $nodeVersion = (node -p "process.versions.node").Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Node.js-Version konnte nicht ermittelt werden.' }
    Write-Host "[Shadxw] Node.js $nodeVersion" -ForegroundColor Cyan
    Write-Host "[Shadxw] Rust: $(& rustc --version)" -ForegroundColor Cyan
    if ($LASTEXITCODE -ne 0) { throw 'rustc konnte nicht gestartet werden.' }
    Write-Host "[Shadxw] Cargo: $(& cargo --version)" -ForegroundColor Cyan
    if ($LASTEXITCODE -ne 0) { throw 'cargo konnte nicht gestartet werden.' }

    if (-not (Test-Path (Join-Path $PSScriptRoot 'node_modules'))) {
        Write-Host '[Shadxw] Installiere Frontend-Abhängigkeiten …' -ForegroundColor Cyan
        & npm install
        if ($LASTEXITCODE -ne 0) { throw "npm install ist mit Exitcode $LASTEXITCODE fehlgeschlagen." }
    }

    Write-Host ''
    Write-Host '[Shadxw] Starte Tauri-Entwicklungsbuild …' -ForegroundColor Green
    Write-Host '[Shadxw] Bei einem Fehler bleibt dieses Fenster geöffnet.' -ForegroundColor DarkGray
    & npm run tauri dev
    $tauriExitCode = $LASTEXITCODE
    if ($tauriExitCode -ne 0) {
        throw "Tauri wurde mit Exitcode $tauriExitCode beendet. Siehe Fehlermeldung und Startprotokoll."
    }

    Write-Host '[Shadxw] Tauri-Prozess wurde beendet.' -ForegroundColor Yellow
} catch {
    $startExitCode = 1
    Write-Host ''
    Write-Host '  SHADXW STARTFEHLER' -ForegroundColor Red
    Write-Host '  ------------------' -ForegroundColor Red
    Write-Host ($_.Exception.Message) -ForegroundColor Red
    if ($_.ScriptStackTrace) {
        Write-Host ''
        Write-Host 'PowerShell-Stacktrace:' -ForegroundColor DarkYellow
        Write-Host $_.ScriptStackTrace -ForegroundColor DarkGray
    }
} finally {
    if ($transcriptStarted) {
        try { Stop-Transcript | Out-Null } catch { }
    }

    Write-Host ''
    Write-Host "[Shadxw] Diagnoseprotokoll: $logPath" -ForegroundColor Cyan
    if ($startExitCode -ne 0) {
        Write-Host '[Shadxw] Kopiere den Inhalt dieser Fehlermeldung oder sende die Logdatei.' -ForegroundColor Yellow
    }
    Write-Host ''
    Read-Host 'Drücke ENTER, um dieses Fenster zu schließen'
}

# Kein `exit`: Wenn das Skript aus einer bereits offenen PowerShell gestartet wurde,
# bleibt die Sitzung nach der Diagnose ebenfalls verfügbar.
$global:LASTEXITCODE = $startExitCode
