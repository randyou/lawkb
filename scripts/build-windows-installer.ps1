param(
    [Parameter(Mandatory = $true)]
    [string]$PackageDir,
    [string]$Version = "",
    [string]$OutputDir = "",
    [string]$MakensisPath = "",
    [switch]$SelfSign,
    [string]$SignToolPath = "",
    [string]$CertificateThumbprint = "",
    [string]$CertificateSubject = "CN=LawKB Local Acceptance",
    [switch]$AllowUnsignedPackage,
    [switch]$NoShortcuts
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

function Fail([string]$Message) {
    throw "Windows installer build failed: $Message"
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Resolve-Tool([string]$Requested, [string]$Label, [string[]]$Fallbacks) {
    $candidates = @()
    if ($Requested) {
        $candidates += $Requested
    }
    if ($Label -eq "makensis.exe" -and $env:MAKENSIS_PATH) {
        $candidates += $env:MAKENSIS_PATH
    }
    $command = Get-Command $Label -ErrorAction SilentlyContinue
    if ($command) {
        $candidates += $command.Source
    }
    $candidates += $Fallbacks
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    return ""
}

function Write-Utf8NoBom([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

$packageRoot = (Resolve-Path -LiteralPath $PackageDir -ErrorAction Stop).Path
if (-not (Test-Path -LiteralPath $packageRoot -PathType Container)) {
    Fail "PackageDir is not a directory: $PackageDir"
}
$manifests = @(Get-ChildItem -LiteralPath $packageRoot -Recurse -Filter "release-manifest.json" -File)
if ($manifests.Count -ne 1) {
    Fail "package must contain exactly one release-manifest.json"
}
$manifestPath = $manifests[0].FullName
if ((Split-Path -Parent $manifestPath) -ne $packageRoot) {
    Fail "release-manifest.json must be at the package root"
}
try {
    $manifest = [IO.File]::ReadAllText($manifestPath, [Text.Encoding]::UTF8) | ConvertFrom-Json
} catch {
    Fail "release-manifest.json is not valid JSON: $($_.Exception.Message)"
}
if ([int]$manifest.schema_version -ne 1 -or -not $manifest.package) {
    Fail "unsupported release manifest"
}
if ([string]$manifest.package.platform -ne "windows-x86_64") {
    Fail "installer requires a windows-x86_64 package"
}
$manifestVersion = [string]$manifest.package.version
if (-not $Version) {
    $Version = $manifestVersion
}
if ($manifestVersion -ne $Version) {
    Fail "requested version '$Version' does not match package version '$manifestVersion'"
}
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.-]+)?$') {
    Fail "version is not semantic: $Version"
}
if ($manifest.package.signed -ne $true -and -not $AllowUnsignedPackage) {
    Fail "package is unsigned; pass -AllowUnsignedPackage only for development tests"
}

$verifier = Join-Path $packageRoot "verify-package.ps1"
if (-not (Test-Path -LiteralPath $verifier -PathType Leaf)) {
    Fail "package verifier is missing: $verifier"
}
$verifyOutput = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $verifier -PackageDir $packageRoot 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) {
    Fail "input package failed verification:`n$verifyOutput"
}

$makensis = Resolve-Tool $MakensisPath "makensis.exe" @(
    "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
    "$env:ProgramFiles\NSIS\makensis.exe"
)
if (-not $makensis) {
    Fail "makensis.exe was not found. Install NSIS (winget install --id NSIS.NSIS -e) or pass -MakensisPath."
}

if (-not $OutputDir) {
    $OutputDir = Join-Path $repo "dist"
}
$outputRoot = [IO.Path]::GetFullPath($OutputDir)
if (-not (Test-Path -LiteralPath $outputRoot)) {
    New-Item -ItemType Directory -Path $outputRoot -Force | Out-Null
}
$outputRoot = (Resolve-Path -LiteralPath $outputRoot).Path.TrimEnd("\")
$installerName = "lawkb-v$Version-windows-x64-setup.exe"
$installerPath = Join-Path $outputRoot $installerName
if (Test-Path -LiteralPath $installerPath) {
    Remove-Item -LiteralPath $installerPath -Force
}

$files = @(Get-ChildItem -LiteralPath $packageRoot -Recurse -File | Sort-Object FullName)
if ($files.Count -lt 8) {
    Fail "package contains unexpectedly few files"
}
$digestLines = New-Object System.Collections.Generic.List[string]
$payloadBytes = [long]0
foreach ($file in $files) {
    $relative = $file.FullName.Substring($packageRoot.Length + 1).Replace("\", "/")
    $fileDigest = Get-Sha256 $file.FullName
    $payloadBytes += $file.Length
    $digestLines.Add("$relative`t$($file.Length)`t$fileDigest")
}
$treeHash = [Security.Cryptography.SHA256]::Create()
try {
    $payloadDigest = ([BitConverter]::ToString(
        $treeHash.ComputeHash([Text.Encoding]::UTF8.GetBytes(($digestLines -join "`n") + "`n"))
    ) -replace "-", "").ToLowerInvariant()
} finally {
    $treeHash.Dispose()
}

if ($Version -match '^([0-9]+)\.([0-9]+)\.([0-9]+)') {
    $versionQuad = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"
} else {
    $versionQuad = "0.1.0.0"
}
$signingMode = if ($manifest.package.signature_status) {
    ([string]$manifest.package.signature_status).ToLowerInvariant()
} else {
    "unsigned"
}
$payloadKb = [int][Math]::Ceiling($payloadBytes / 1024.0)
$nsi = Join-Path $PSScriptRoot "windows-installer.nsi"
$arguments = @(
    "/V2",
    "/DVERSION=$Version",
    "/DVERSION_QUAD=$versionQuad",
    "/DSOURCE_DIR=$packageRoot",
    "/DOUTPUT_EXE=$installerPath",
    "/DPAYLOAD_SHA256=$payloadDigest",
    "/DPAYLOAD_SIZE_KB=$payloadKb",
    "/DSIGNING_MODE=$signingMode",
    $nsi
)
if ($NoShortcuts) {
    $arguments = @($arguments[0..($arguments.Count - 2)], "/DSKIP_SHORTCUTS=1", $nsi)
}
$compileOutput = & $makensis @arguments 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) {
    Fail "makensis failed with exit $LASTEXITCODE`n$compileOutput"
}
if (-not (Test-Path -LiteralPath $installerPath -PathType Leaf)) {
    Fail "makensis did not create $installerPath"
}

$signingEvidence = $null
if ($SelfSign) {
    $certificateOutput = Join-Path $outputRoot "lawkb-installer-self-signed.cer"
    $signArguments = @{
        Files = @($installerPath)
        Subject = $CertificateSubject
        CertificateOutputPath = $certificateOutput
        SignToolPath = $SignToolPath
    }
    if (-not [string]::IsNullOrWhiteSpace($CertificateThumbprint)) {
        $signArguments.CertificateThumbprint = $CertificateThumbprint
    }
    $signingEvidence = & (Join-Path $PSScriptRoot "sign-windows-self-signed.ps1") @signArguments
    if (-not $signingEvidence -or [string]$signingEvidence.mode -ne "self-signed") {
        Fail "installer self-signing returned no verification evidence"
    }
}

$installerHash = Get-Sha256 $installerPath
Write-Utf8NoBom ($installerPath + ".sha256") "$installerHash  $installerName`n"
$metadata = [ordered]@{
    schema_version = 1
    installer = [ordered]@{
        name = $installerName
        version = $Version
        size = (Get-Item -LiteralPath $installerPath).Length
        sha256 = $installerHash
        signed = [bool]$SelfSign
        signature_mode = $(if ($SelfSign) { "self-signed-local-acceptance" } else { "unsigned" })
        signing = $signingEvidence
    }
    payload = [ordered]@{
        platform = "windows-x86_64"
        package_version = $manifestVersion
        package_signed = [bool]$manifest.package.signed
        package_signature_status = $signingMode
        file_count = $files.Count
        bytes = $payloadBytes
        tree_sha256 = $payloadDigest
    }
    boundaries = @(
        "Per-user install under LOCALAPPDATA by default.",
        "Uninstaller removes only the app subdirectory, shortcuts, and uninstall registry keys.",
        "User workspaces, backups, APPDATA preferences, and model packs outside the install directory are preserved.",
        "Self-signed installers are local acceptance artifacts, not public-CA release signatures."
    )
}
Write-Utf8NoBom ($installerPath + ".manifest.json") ($metadata | ConvertTo-Json -Depth 12)

Write-Output "installer=$installerPath"
Write-Output "installer_size=$((Get-Item -LiteralPath $installerPath).Length)"
Write-Output "installer_sha256=$installerHash"
Write-Output "payload_tree_sha256=$payloadDigest"
Write-Output "payload_files=$($files.Count)"
Write-Output "signature_mode=$(if ($SelfSign) { 'self-signed-local-acceptance' } else { 'unsigned' })"
