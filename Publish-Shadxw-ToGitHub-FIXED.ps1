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
        throw "Git command failed (exit code $LASTEXITCODE): git $($Arguments -join ' ')"
    }
}

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    throw 'Git for Windows is not installed or is not in PATH.'
}

$SourceRoot = (Resolve-Path -LiteralPath $SourceRoot).Path
if (-not (Test-Path (Join-Path $SourceRoot 'package.json')) -or
    -not (Test-Path (Join-Path $SourceRoot 'src-tauri\Cargo.toml'))) {
    throw "Source folder is not a Shadxw project root: $SourceRoot"
}

Write-Host ''
Write-Host 'SHADXW SOURCE PUBLISHER' -ForegroundColor White
Write-Host '-----------------------' -ForegroundColor DarkGray
Write-Host "Source: $SourceRoot"
Write-Host "Target: $ClonePath"
Write-Host "Branch: $Branch"
Write-Host ''

if (Test-Path (Join-Path $ClonePath '.git')) {
    $existingChanges = & git -C $ClonePath status --porcelain
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not read Git status in the existing clone.'
    }
    if ($existingChanges) {
        throw "The target clone contains local changes. Back them up or choose another ClonePath: $ClonePath"
    }
    Invoke-Git @('-C', $ClonePath, 'pull', '--rebase', 'origin', $Branch)
}
elseif (Test-Path $ClonePath) {
    throw "Target exists but is not a Git repository: $ClonePath. Rename it or choose another ClonePath."
}
else {
    $parent = Split-Path -Parent $ClonePath
    New-Item -ItemType Directory -Force -Path $parent | Out-Null
    Invoke-Git @('clone', '--branch', $Branch, $RepositoryUrl, $ClonePath)
}

# Exclude generated output, dependency caches, downloaded game data and local secrets.
$excludedDirs = @(
    '.git', 'node_modules', 'target', 'dist', 'logs', 'game', 'libraries',
    'versions', 'java-runtime', 'instances', 'screenshots', 'shaderpacks',
    'resourcepacks', 'mods', 'saves', '.cache', '.vite', 'coverage',
    '.idea', '.vs'
)
$excludedFiles = @(
    '.env', '.env.*', '*.log', '*.dmp', '*.db', '*.sqlite', '*.sqlite3',
    'credentials.json', 'token.json', 'tokens.json', 'auth.json'
)

$robocopyArgs = @($SourceRoot, $ClonePath, '/E', '/R:1', '/W:1', '/NFL', '/NDL', '/NP')
$robocopyArgs += '/XD'
$robocopyArgs += $excludedDirs
$robocopyArgs += '/XF'
$robocopyArgs += $excludedFiles
& robocopy @robocopyArgs
$copyExit = $LASTEXITCODE
if ($copyExit -ge 8) {
    throw "Robocopy failed with exit code $copyExit. Source files may be incomplete."
}

# Check common secret-bearing files before staging.
$forbidden = @('.env', 'auth.log', 'startup.log', 'credentials.json', 'token.json', 'tokens.json', 'auth.json')
foreach ($name in $forbidden) {
    if (Test-Path (Join-Path $ClonePath $name)) {
        throw "Safety stop: '$name' exists in the repository target. Remove it before publishing."
    }
}

Invoke-Git @('-C', $ClonePath, 'add', '-A')
$status = & git -C $ClonePath status --short
if ($LASTEXITCODE -ne 0) {
    throw 'Could not read Git status after staging.'
}
if (-not $status) {
    Write-Host 'No changes to publish. The repository is already up to date.' -ForegroundColor Green
    exit 0
}

Write-Host 'Changes to be published:' -ForegroundColor Cyan
$status | ForEach-Object { Write-Host "  $_" }
Write-Host ''

$userName = & git -C $ClonePath config user.name
$userEmail = & git -C $ClonePath config user.email
if (-not $userName -or -not $userEmail) {
    throw "Git commit identity is missing. Configure it in the target folder:`n  git -C `"$ClonePath`" config user.name `"Your Name`"`n  git -C `"$ClonePath`" config user.email `"Your GitHub email`"`nThen run this script again."
}

Invoke-Git @('-C', $ClonePath, 'commit', '-m', 'chore: publish Shadxw source')
Invoke-Git @('-C', $ClonePath, 'push', 'origin', $Branch)

Write-Host ''
Write-Host 'Shadxw source was successfully pushed to GitHub.' -ForegroundColor Green
Write-Host 'Repository: https://github.com/OppaX2/Shadxw'
Write-Host "Local Git clone: $ClonePath"
Start-Process 'https://github.com/OppaX2/Shadxw'
