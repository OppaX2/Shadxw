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
