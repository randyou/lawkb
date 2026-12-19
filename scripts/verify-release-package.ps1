param(
    [Parameter(Mandatory = $true)]
    [string]$PackageDir
)

$ErrorActionPreference = "Stop"

function Fail([string]$Message) {
    throw "package verification failed: $Message"
}

function Assert-SafeRelativePath([string]$Value, [string]$Label) {
    if ([string]::IsNullOrWhiteSpace($Value)) {
        Fail "$Label path must not be empty"
    }
    if ($Value.Contains("\") -or $Value.StartsWith("/") -or $Value -match '^[A-Za-z]:') {
        Fail "$Label must be a safe relative POSIX path: $Value"
    }
    $parts = $Value.Split("/")
    foreach ($part in $parts) {
        if ($part -eq "" -or $part -eq "." -or $part -eq ".." -or $part.Contains(":")) {
            Fail "$Label contains an unsafe path component: $Value"
        }
    }
}

function Resolve-PackagePath([string]$Root, [string]$Relative) {
    Assert-SafeRelativePath $Relative "package file"
    $candidate = [IO.Path]::GetFullPath((Join-Path $Root ($Relative -replace "/", "\")))
    $prefix = $Root.TrimEnd("\") + "\"
    if (-not $candidate.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        Fail "path escapes package root: $Relative"
    }
    return $candidate
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Assert-RegularFile([string]$Path, [string]$Label) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        Fail "$Label is missing: $Path"
    }
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        Fail "$Label must not be a symlink or reparse point: $Path"
    }
}

if (-not (Test-Path -LiteralPath $PackageDir -PathType Container)) {
    Fail "package directory does not exist: $PackageDir"
}
$root = (Resolve-Path -LiteralPath $PackageDir).Path.TrimEnd("\")
$manifestPath = Join-Path $root "release-manifest.json"
Assert-RegularFile $manifestPath "release-manifest.json"
try {
    $manifest = ([IO.File]::ReadAllText($manifestPath, [Text.Encoding]::UTF8) | ConvertFrom-Json)
} catch {
    Fail "release-manifest.json is not valid JSON: $($_.Exception.Message)"
}

if ($manifest.schema_version -ne 1) {
    Fail "unsupported manifest schema_version"
}
if ([string]::IsNullOrWhiteSpace($manifest.release)) {
    Fail "manifest release must not be empty"
}
if (-not $manifest.package -or $manifest.package.platform -ne "windows-x86_64") {
    Fail "manifest package.platform must be windows-x86_64"
}
if (-not $manifest.components -or $manifest.components.Count -eq 0) {
    Fail "manifest must declare components"
}

$declared = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
$allowed = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
foreach ($fixed in @("release-manifest.json", "README.md", "LICENSE", "THIRD_PARTY_NOTICES.md", "verify-package.ps1")) {
    [void]$allowed.Add($fixed)
}

function Add-Allowed([string]$Path) {
    [void]$allowed.Add($Path)
}

function Verify-DeclaredFile([string]$Relative, [string]$Sha256, [long]$Size, [string]$Label) {
    Assert-SafeRelativePath $Relative $Label
    if ($Sha256 -notmatch '^[0-9a-f]{64}$') {
        Fail "$Label sha256 must be 64 lowercase hex characters"
    }
    if ($Size -le 0) {
        Fail "$Label size must be positive"
    }
    $full = Resolve-PackagePath $root $Relative
    Assert-RegularFile $full $Label
    if ((Get-Item -LiteralPath $full).Length -ne $Size) {
        Fail "$Label size mismatch: $Relative"
    }
    $actual = Get-Sha256 $full
    if ($actual -ne $Sha256) {
        Fail "$Label sha256 mismatch: $Relative"
    }
    [void]$declared.Add($Relative)
    Add-Allowed $Relative
}

$componentIds = @{}
$modelPackArtifacts = @()
$runtimeArtifacts = @()
foreach ($component in $manifest.components) {
    if ([string]::IsNullOrWhiteSpace($component.id)) {
        Fail "component id must not be empty"
    }
    $id = [string]$component.id
    if ($componentIds.ContainsKey($id)) {
        Fail "duplicate component id: $id"
    }
    $componentIds[$id] = $component
    if ([string]::IsNullOrWhiteSpace($component.license) -or $component.license -eq "UNRESOLVED") {
        Fail "component $id has no resolved license"
    }
    if ($component.required -and -not $component.builtin -and $null -eq $component.artifact) {
        Fail "required component $id has no packaged artifact"
    }
    if ($null -ne $component.artifact) {
        Verify-DeclaredFile ([string]$component.artifact) ([string]$component.sha256) ([long]$component.size) "component $id"
        if ($component.kind -eq "model-pack") {
            $modelPackArtifacts += [string]$component.artifact
        }
        if ($component.kind -eq "runtime") {
            $runtimeArtifacts += [string]$component.artifact
        }
    }
    if ($component.PSObject.Properties.Name -contains "files") {
        foreach ($file in $component.files) {
            Verify-DeclaredFile ([string]$file.path) ([string]$file.sha256) ([long]$file.size) "component $id file"
        }
    }
}

$expectedBinaries = @{
    "lawkb-cli" = "bin/lawkb-cli.exe"
    "lawkb-worker" = "bin/lawkb-worker.exe"
    "lawkb-desktop" = "bin/lawkb-desktop.exe"
}
foreach ($id in $expectedBinaries.Keys) {
    if (-not $componentIds.ContainsKey($id)) {
        Fail "required component is missing: $id"
    }
    if ([string]$componentIds[$id].artifact -ne $expectedBinaries[$id]) {
        Fail "component $id must point to $($expectedBinaries[$id])"
    }
}
if (-not $componentIds.ContainsKey("evidence-policy")) {
    Fail "required app configuration component is missing: evidence-policy"
}
if ([string]$componentIds["evidence-policy"].kind -ne "configuration") {
    Fail "component evidence-policy must have kind configuration"
}
if ($componentIds["evidence-policy"].required -ne $true) {
    Fail "component evidence-policy must be required"
}
if ([string]$componentIds["evidence-policy"].artifact -ne "config/evidence-policy.json") {
    Fail "component evidence-policy must point to config/evidence-policy.json"
}

foreach ($document in @("README.md", "LICENSE", "THIRD_PARTY_NOTICES.md", "verify-package.ps1")) {
    $documentPath = Resolve-PackagePath $root $document
    Assert-RegularFile $documentPath $document
    Add-Allowed $document
}

# An embedding pack is self-describing: verify every file listed by the
# packaged embedding-pack.json, even if the outer manifest omitted one.
foreach ($packManifestRelative in $modelPackArtifacts) {
    if ([IO.Path]::GetFileName($packManifestRelative) -ne "embedding-pack.json") {
        continue
    }
    $packRootRelative = [IO.Path]::GetDirectoryName($packManifestRelative) -replace "\\", "/"
    $packManifestPath = Resolve-PackagePath $root $packManifestRelative
    try {
        $packManifest = ([IO.File]::ReadAllText($packManifestPath, [Text.Encoding]::UTF8) | ConvertFrom-Json)
    } catch {
        Fail "embedding-pack.json is not valid JSON: $packManifestRelative"
    }
    if ($packManifest.format_version -ne 1) {
        Fail "embedding pack format_version must be 1"
    }
    if ([string]::IsNullOrWhiteSpace($packManifest.license)) {
        Fail "embedding pack license must not be empty"
    }
    if (-not $packManifest.files -or $packManifest.files.Count -eq 0) {
        Fail "embedding pack must declare files"
    }
    foreach ($file in $packManifest.files) {
        Assert-SafeRelativePath ([string]$file.path) "embedding pack file"
        $relative = (($packRootRelative.TrimEnd("/")) + "/" + [string]$file.path)
        if (-not $declared.Contains($relative)) {
            Fail "embedding pack file is not declared by release-manifest.json: $relative"
        }
        $full = Resolve-PackagePath $root $relative
        if ((Get-Item -LiteralPath $full).Length -ne [long]$file.size) {
            Fail "embedding pack size mismatch: $relative"
        }
        if ((Get-Sha256 $full) -ne ([string]$file.sha256).ToLowerInvariant()) {
            Fail "embedding pack sha256 mismatch: $relative"
        }
    }
}

# Scan the whole package so undeclared binaries, DLLs, weights, or traversal
# artifacts cannot hide beside declared files.
$packageFiles = @{}
$entries = Get-ChildItem -LiteralPath $root -Recurse -Force
foreach ($entry in $entries) {
    if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        Fail "package must not contain symlinks or reparse points: $($entry.FullName)"
    }
    if (-not $entry.PSIsContainer) {
        $relative = $entry.FullName.Substring($root.Length + 1) -replace "\\", "/"
        $packageFiles[$relative] = $entry
        if (-not $allowed.Contains($relative)) {
            Fail "undeclared file in package: $relative"
        }
    }
}

foreach ($relative in $packageFiles.Keys) {
    if ($relative.StartsWith("models/") -and $modelPackArtifacts.Count -eq 0) {
        Fail "model files are present without a declared model-pack component: $relative"
    }
    $name = [IO.Path]::GetFileName($relative)
    if ($name -eq "onnxruntime.dll" -and -not $componentIds.ContainsKey("onnxruntime-cpu")) {
        Fail "onnxruntime.dll is present without the onnxruntime-cpu runtime component"
    }
    if (($name -like "ggml*.dll" -or $name -like "*llama*.dll") -and -not $componentIds.ContainsKey("embedded-llama-runtime")) {
        Fail "native llama runtime DLL is present without embedded-llama-runtime: $relative"
    }
}

if ($manifest.package.signed -eq $true -and
    [string]$manifest.package.signature_status -eq "self-signed-local-acceptance") {
    if (-not $componentIds.ContainsKey("self-signed-certificate")) {
        Fail "self-signed package is missing the self-signed-certificate component"
    }
    if ([string]$componentIds["self-signed-certificate"].artifact -ne "trust/lawkb-self-signed.cer") {
        Fail "self-signed-certificate must point to trust/lawkb-self-signed.cer"
    }
    $expectedThumbprint = ([string]$manifest.package.signature_thumbprint -replace "\s", "").ToUpperInvariant()
    if ($expectedThumbprint -notmatch '^[0-9A-F]{40}$') {
        Fail "self-signed package must record a valid signer thumbprint"
    }
    if ([string]$manifest.package.signature_certificate_sha256 -notmatch '^[0-9a-f]{64}$') {
        Fail "self-signed package must record a valid certificate SHA-256"
    }
    if ((Get-Sha256 (Resolve-PackagePath $root "trust/lawkb-self-signed.cer")) -ne
        [string]$manifest.package.signature_certificate_sha256) {
        Fail "self-signed public certificate SHA-256 does not match the manifest"
    }
    foreach ($binaryRelative in @(
        "bin/lawkb-cli.exe",
        "bin/lawkb-worker.exe",
        "bin/lawkb-desktop.exe"
    )) {
        $binaryPath = Resolve-PackagePath $root $binaryRelative
        $signature = Get-AuthenticodeSignature -LiteralPath $binaryPath
        if ($signature.SignatureType -ne "Authenticode" -or
            -not $signature.SignerCertificate -or
            $signature.SignerCertificate.Thumbprint -ne $expectedThumbprint) {
            Fail "self-signed Authenticode signer is missing or mismatched: $binaryRelative"
        }
        if ($signature.Status -notin @("Valid", "UnknownError")) {
            Fail "self-signed Authenticode signature is invalid for $binaryRelative`: $($signature.Status)"
        }
    }
}

Write-Output ("verified package: {0} manifest component(s), {1} file(s), {2} declared artifact(s)" -f $manifest.components.Count, $packageFiles.Count, $declared.Count)
