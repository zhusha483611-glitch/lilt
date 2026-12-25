param(
    [string]$Version = "",
    [string]$Target = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot

if ([string]::IsNullOrWhiteSpace($Version)) {
    $match = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "([^"]+)"' | Select-Object -First 1
    if (-not $match) {
        throw "Could not read version from Cargo.toml"
    }
    $Version = $match.Matches[0].Groups[1].Value
}

if (-not $SkipBuild) {
    $cargo = Get-Command cargo -ErrorAction Stop
    Push-Location $root
    try {
        $arguments = @("build", "--locked", "--release", "--features", "desktop")
        if (-not [string]::IsNullOrWhiteSpace($Target)) {
            $arguments += @("--target", $Target)
        }
        & $cargo.Source @arguments
        if ($LASTEXITCODE -ne 0) {
            exit $LASTEXITCODE
        }
    } finally {
        Pop-Location
    }
}

if ([string]::IsNullOrWhiteSpace($Target)) {
    $sourceExe = Join-Path $root "target\release\lilt.exe"
} else {
    $sourceExe = Join-Path $root "target\$Target\release\lilt.exe"
}
if (-not (Test-Path $sourceExe)) {
    throw "Built executable not found: $sourceExe"
}

$bootstrapper = Join-Path $root "scripts\MicrosoftEdgeWebView2Setup.exe"
if (-not (Test-Path $bootstrapper)) {
    Write-Host "Downloading Microsoft Edge WebView2 Evergreen Bootstrapper..."
    Invoke-WebRequest -Uri "https://go.microsoft.com/fwlink/p/?LinkId=2124703" -OutFile $bootstrapper -UseBasicParsing
}
if ((Get-Item $bootstrapper).Length -lt 100000) {
    throw "WebView2 bootstrapper download looks invalid: $bootstrapper"
}

$isccCandidates = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:ProgramData\chocolatey\bin\ISCC.exe"
)
$iscc = $isccCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($command) {
        $iscc = $command.Source
    }
}
if (-not $iscc) {
    throw "Inno Setup ISCC.exe was not found. Install Inno Setup 6 and rerun."
}

$outputDir = Join-Path $root "dist-windows"
$scriptPath = Join-Path $root "scripts\lilt-installer.iss"
& $iscc "/DAppVersion=$Version" "/DSourceExe=$sourceExe" "/DSourceWebView2=$bootstrapper" "/DOutputDir=$outputDir" $scriptPath
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$installer = Get-ChildItem (Join-Path $outputDir "Lilt-Setup-$Version-x64.exe") -ErrorAction Stop
$hash = (Get-FileHash $installer.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
$checksumPath = "$($installer.FullName).sha256"
"$hash  $($installer.Name)" | Set-Content -Path $checksumPath -Encoding ascii
Write-Host "Built $($installer.FullName)"
Write-Host "Wrote $checksumPath"
