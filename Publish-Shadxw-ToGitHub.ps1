[CmdletBinding()]
param(
    [string]$SourceRoot = $PSScriptRoot,
    [string]$RepositoryUrl = 'https://github.com/OppaX2/Shadxw.git',
    [string]$Branch = 'main',
    [string]$ClonePath = (Join-Path $env:USERPROFILE 'Downloads\Shadxw-GitHub-Publish')
)

$ErrorActionPreference = 'Stop'

function Invoke-Git {
    param([string[]]$Arguments)
    & git @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "Git-Befehl fehlgeschlagen (Exitcode $LASTEXITCODE): git $($Arguments -join ' ')"
    }
}

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    throw 'Git ist nicht installiert. Installiere Git for Windows und starte dieses Skript erneut.'
}

$SourceRoot = (Resolve-Path -LiteralPath $SourceRoot).Path
if (-not (Test-Path (Join-Path $SourceRoot 'package.json')) -or
    -not (Test-Path (Join-Path $SourceRoot 'src-tauri\Cargo.toml'))) {
    throw "Der Quellordner sieht nicht wie das Shadxw-Projekt aus: $SourceRoot"
}

Write-Host ''
Write-Host 'SHADXW SOURCE PUBLISHER' -ForegroundColor White
Write-Host '-----------------------' -ForegroundColor DarkGray
Write-Host "Quelle:   $SourceRoot"
Write-Host "Ziel:     $ClonePath"
Write-Host "Branch:   $Branch"
Write-Host ''

if (Test-Path (Join-Path $ClonePath '.git')) {
    $existingChanges = & git -C $ClonePath status --porcelain
    if ($LASTEXITCODE -ne 0) { throw 'Git-Status des vorhandenen Clone-Ordners konnte nicht gelesen werden.' }
    if ($existingChanges) {
        throw "Der Zielordner enthält eigene Änderungen. Bitte sichere/committe diese zuerst oder ändere ClonePath: $ClonePath"
    }
    Invoke-Git @("-C", $ClonePath, "pull", "--rebase", "origin", $Branch)
} elseif (Test-Path $ClonePath) {
    throw "Der Zielordner existiert, ist aber kein Git-Repository: $ClonePath`nBenenne ihn um oder ändere ClonePath."
} else {
    $parent = Split-Path -Parent $ClonePath
    New-Item -ItemType Directory -Force -Path $parent | Out-Null
    Invoke-Git @("clone", "--branch", $Branch, $RepositoryUrl, $ClonePath)
}

$excludedDirs = @(
    '.git', 'node_modules', 'target', 'dist', 'logs', 'game', 'assets', 'libraries',
    'versions', 'java-runtime', 'instances', 'screenshots', 'shaderpacks',
    'resourcepacks', 'mods', 'saves', '.cache', '.vite', 'coverage', '.idea', '.vscode'
)
$excludedFiles = @(
    '.env', '.env.*', '*.log', '*.dmp', '*.db', '*.sqlite', '*.sqlite3',
    'credentials.json', 'token.json', 'tokens.json'
)

$robocopyArgs = @($SourceRoot, $ClonePath, '/E', '/R:1', '/W:1', '/NFL', '/NDL', '/NP')
$robocopyArgs += '/XD'
$robocopyArgs += $excludedDirs
$robocopyArgs += '/XF'
$robocopyArgs += $excludedFiles
& robocopy @robocopyArgs
$copyExit = $LASTEXITCODE
if ($copyExit -ge 8) {
    throw "Quelldateien konnten nicht vollständig kopiert werden (Robocopy Exitcode $copyExit)."
}

$forbidden = @('.env', 'auth.log', 'startup.log', 'credentials.json', 'token.json', 'tokens.json')
foreach ($name in $forbidden) {
    if (Test-Path (Join-Path $ClonePath $name)) {
        throw "Sicherheitsstopp: '$name' liegt im Repository-Ziel. Bitte entfernen und erneut starten."
    }
}

Invoke-Git @("-C", $ClonePath, "add", "-A")
$status = & git -C $ClonePath status --short
if ($LASTEXITCODE -ne 0) { throw 'Git-Status konnte nicht gelesen werden.' }
if (-not $status) {
    Write-Host 'Keine Änderungen vorhanden – das Repository ist bereits aktuell.' -ForegroundColor Green
    exit 0
}

Write-Host 'Folgende Änderungen werden veröffentlicht:' -ForegroundColor Cyan
$status | ForEach-Object { Write-Host "  $_" }
Write-Host ''

$userName = & git -C $ClonePath config user.name
$userEmail = & git -C $ClonePath config user.email
if (-not $userName -or -not $userEmail) {
    throw "Git benötigt einmalig eine Commit-Identität. Setze sie im Zielordner mit:`n  git -C `"$ClonePath`" config user.name `"Dein Name`"`n  git -C `"$ClonePath`" config user.email `"Deine GitHub-E-Mail`"`nDanach das Skript erneut starten."
}

Invoke-Git @("-C", $ClonePath, "commit", "-m", "chore: publish Shadxw v0.5.5 source")
Invoke-Git @("-C", $ClonePath, "push", "origin", $Branch)

Write-Host ''
Write-Host 'Shadxw-Quellcode wurde erfolgreich auf GitHub veröffentlicht.' -ForegroundColor Green
Write-Host "Repository: https://github.com/OppaX2/Shadxw"
Write-Host "Lokaler Git-Clone: $ClonePath"
Start-Process 'https://github.com/OppaX2/Shadxw'
