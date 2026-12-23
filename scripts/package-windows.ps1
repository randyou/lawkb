param(
    [string]$Version = "",
    [ValidateSet("debug", "release")]
    [string]$Profile = "release",
    [string]$OutputRoot = "",
    [switch]$SkipBuild,
    [switch]$DoNotZip,
    [string]$CliPath = "",
    [string]$WorkerPath = "",
    [string]$DesktopPath = "",
    [string]$EmbeddingPack = "",
    [string]$OnnxRuntimeDll = "",
    [string]$EmbeddedModelPath = "",
    [string]$EmbeddedModelManifest = "",
    [string]$EmbeddedWorkerPath = "",
    [string]$EmbeddedRuntimeDir = "",
    [string]$ProjectLicenseFile = "",
    [switch]$SelfSign,
    [string]$CertificateThumbprint = "",
    [string]$CertificateSubject = "CN=LawKB Local Acceptance",
    [string]$SignToolPath = ""
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

function Fail([string]$Message) {
    throw "packaging failed: $Message"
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
    return $item.FullName
}

function Assert-RegularDirectory([string]$Path, [string]$Label) {
    if (-not (Test-Path -LiteralPath $Path -PathType Container)) {
        Fail "$Label is missing: $Path"
    }
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        Fail "$Label must not be a symlink or reparse point: $Path"
    }
    return $item.FullName
}

function Assert-SafeRelativePath([string]$Value, [string]$Label) {
    if ([string]::IsNullOrWhiteSpace($Value)) {
        Fail "$Label must not be empty"
    }
    if ($Value.Contains("\") -or $Value.StartsWith("/") -or $Value -match '^[A-Za-z]:') {
        Fail "$Label must be a relative POSIX path: $Value"
    }
    foreach ($part in $Value.Split("/")) {
        if ($part -eq "" -or $part -eq "." -or $part -eq ".." -or $part.Contains(":")) {
            Fail "$Label has an unsafe component: $Value"
        }
    }
}

function Resolve-ContainedPath([string]$Root, [string]$Relative) {
    Assert-SafeRelativePath $Relative "resource path"
    $candidate = [IO.Path]::GetFullPath((Join-Path $Root ($Relative -replace "/", "\")))
    $prefix = $Root.TrimEnd("\") + "\"
    if (-not $candidate.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        Fail "resource path escapes its root: $Relative"
    }
    return $candidate
}

function Read-JsonFile([string]$Path, [string]$Label) {
    Assert-RegularFile $Path $Label | Out-Null
    try {
        return ([IO.File]::ReadAllText($Path, [Text.Encoding]::UTF8) | ConvertFrom-Json)
    } catch {
        Fail "$Label is not valid JSON: $($_.Exception.Message)"
    }
}

function Write-Utf8NoBom([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

function New-Artifact([string]$Id, [string]$Kind, [bool]$Required, [string]$Artifact, [string]$License, [string]$Notes) {
    $full = Resolve-ContainedPath $packageDir $Artifact
    Assert-RegularFile $full "component $Id artifact" | Out-Null
    return [ordered]@{
        id = $Id
        kind = $Kind
        required = $Required
        builtin = $false
        status = "verified"
        platforms = @("windows-x86_64")
        artifact = $Artifact
        sha256 = Get-Sha256 $full
        size = (Get-Item -LiteralPath $full).Length
        license = $License
        notes = $Notes
    }
}

if (-not $Version) {
    $cargoText = [IO.File]::ReadAllText((Join-Path $repo "Cargo.toml"), [Text.Encoding]::UTF8)
    if ($cargoText -notmatch '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') {
        Fail "could not read workspace version from Cargo.toml"
    }
    $Version = $Matches[1]
}
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+([+-][A-Za-z0-9.-]+)?$') {
    Fail "version must be a simple semantic version, got: $Version"
}

if (-not $OutputRoot) {
    $OutputRoot = Join-Path $repo "dist"
}
$outputRootFull = [IO.Path]::GetFullPath($OutputRoot)
if (-not (Test-Path -LiteralPath $outputRootFull)) {
    New-Item -ItemType Directory -Path $outputRootFull | Out-Null
}
$outputRootFull = (Resolve-Path -LiteralPath $outputRootFull).Path.TrimEnd("\")
$packageName = "lawkb-v$Version-windows-x64"
$packageDir = Join-Path $outputRootFull $packageName
$zipPath = Join-Path $outputRootFull ($packageName + ".zip")
$outputPrefix = $outputRootFull + "\"
if (-not ([IO.Path]::GetFullPath($packageDir)).StartsWith($outputPrefix, [StringComparison]::OrdinalIgnoreCase)) {
    Fail "package directory escapes OutputRoot"
}

if (-not $ProjectLicenseFile) {
    $ProjectLicenseFile = Join-Path $repo "LICENSE"
}
$projectLicenseFile = Assert-RegularFile ([IO.Path]::GetFullPath($ProjectLicenseFile)) "project license file"

$hasEmbedding = -not [string]::IsNullOrWhiteSpace($EmbeddingPack)
$hasOnnx = -not [string]::IsNullOrWhiteSpace($OnnxRuntimeDll)
if ($hasEmbedding -ne $hasOnnx) {
    Fail "-EmbeddingPack and -OnnxRuntimeDll must be supplied together"
}

if (-not $SkipBuild) {
    $cargoArguments = @("build", "--locked")
    if ($Profile -eq "release") {
        $cargoArguments += "--release"
    }
    & cargo.exe @cargoArguments -p lawkb-cli
    if ($LASTEXITCODE -ne 0) {
        Fail "CLI cargo build failed with exit code $LASTEXITCODE"
    }
    $workerArguments = @($cargoArguments + @("-p", "lawkb-worker"))
    if ($hasEmbedding) {
        $workerArguments += @("--features", "fastembed-embeddings")
    }
    & cargo.exe @workerArguments
    if ($LASTEXITCODE -ne 0) {
        Fail "worker cargo build failed with exit code $LASTEXITCODE"
    }

    $desktopArguments = @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", (Join-Path $PSScriptRoot "build-desktop.ps1")
    )
    if ($Profile -eq "release") {
        $desktopArguments += "-Release"
    }
    & powershell.exe @desktopArguments
    if ($LASTEXITCODE -ne 0) {
        Fail "desktop build failed with exit code $LASTEXITCODE"
    }
}

$targetDir = Join-Path $repo (Join-Path "target" $Profile)
if (-not $CliPath) {
    $CliPath = Join-Path $targetDir "lawkb-cli.exe"
}
if (-not $WorkerPath) {
    $WorkerPath = Join-Path $targetDir "lawkb-worker.exe"
}
if (-not $DesktopPath) {
    $DesktopPath = Join-Path $targetDir "lawkb-desktop.exe"
}
$cliSource = Assert-RegularFile ([IO.Path]::GetFullPath($CliPath)) "CLI binary"
$workerSource = Assert-RegularFile ([IO.Path]::GetFullPath($WorkerPath)) "worker binary"
$desktopSource = Assert-RegularFile ([IO.Path]::GetFullPath($DesktopPath)) "desktop binary"

$embeddedInputs = @($EmbeddedModelPath, $EmbeddedModelManifest, $EmbeddedWorkerPath, $EmbeddedRuntimeDir)
$hasEmbedded = @($embeddedInputs | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }).Count -gt 0
if ($hasEmbedded) {
    foreach ($required in @($EmbeddedModelPath, $EmbeddedWorkerPath, $EmbeddedRuntimeDir)) {
        if ([string]::IsNullOrWhiteSpace($required)) {
            Fail "embedded GGUF packaging requires -EmbeddedModelPath, -EmbeddedWorkerPath, and -EmbeddedRuntimeDir"
        }
    }
}

if (Test-Path -LiteralPath $packageDir) {
    Remove-Item -LiteralPath $packageDir -Recurse -Force
}
if (-not $DoNotZip -and (Test-Path -LiteralPath $zipPath)) {
    Remove-Item -LiteralPath $zipPath -Force
}
$binDir = Join-Path $packageDir "bin"
New-Item -ItemType Directory -Path $binDir -Force | Out-Null
$configDir = Join-Path $packageDir "config"
New-Item -ItemType Directory -Path $configDir -Force | Out-Null

Copy-Item -LiteralPath $cliSource -Destination (Join-Path $binDir "lawkb-cli.exe")
Copy-Item -LiteralPath $workerSource -Destination (Join-Path $binDir "lawkb-worker.exe")
Copy-Item -LiteralPath $desktopSource -Destination (Join-Path $binDir "lawkb-desktop.exe")
Copy-Item -LiteralPath (Join-Path $repo "config\evidence-policy.json") -Destination (Join-Path $configDir "evidence-policy.json")
Copy-Item -LiteralPath $projectLicenseFile -Destination (Join-Path $packageDir "LICENSE")
Copy-Item -LiteralPath (Join-Path $PSScriptRoot "verify-release-package.ps1") -Destination (Join-Path $packageDir "verify-package.ps1")

$selfSigned = $false
$signingEvidence = $null
$selfSignedCertificateRelative = ""
if ($SelfSign) {
    $packagedCli = Join-Path $binDir "lawkb-cli.exe"
    $packagedWorker = Join-Path $binDir "lawkb-worker.exe"
    $packagedDesktop = Join-Path $binDir "lawkb-desktop.exe"
    $selfSignedCertificateRelative = "trust/lawkb-self-signed.cer"
    $certificateOutput = Resolve-ContainedPath $packageDir $selfSignedCertificateRelative
    $signingEvidence = & (Join-Path $PSScriptRoot "sign-windows-self-signed.ps1") `
        -Files @($packagedCli, $packagedWorker, $packagedDesktop) `
        -Subject $CertificateSubject `
        -CertificateThumbprint $CertificateThumbprint `
        -CertificateOutputPath $certificateOutput `
        -SignToolPath $SignToolPath
    if (-not $signingEvidence -or [string]$signingEvidence.mode -ne "self-signed") {
        Fail "self-signed Authenticode signing did not return verification evidence"
    }
    $selfSigned = $true
}

$signingLabel = if ($selfSigned) { "self-signed local-acceptance" } else { "unsigned development" }
$signingDescription = if ($selfSigned) {
    "The three binaries carry Authenticode signatures from a local self-signed certificate. The certificate is not publicly trusted; this package is for local acceptance and is not a production-signed release."
} else {
    "It is unsigned and does not imply production acceptance."
}
$certificateLine = if ($selfSigned) {
    "- ``trust\lawkb-self-signed.cer``: public certificate for the self-signed local-acceptance signature;"
} else {
    ""
}
$embeddingDiscoveryNote = if ($hasEmbedding) {
    "This package includes the declared Chinese semantic embedding pack and ONNX Runtime. CLI and desktop automatically load ``models\embedding`` when it is present beside the packaged app; explicit ``--embedding-pack`` or ``LAWKB_EMBEDDING_PACK`` still takes precedence. Keep ``bin\onnxruntime.dll`` beside the worker."
} else {
    "This package does not include model weights or an ONNX Runtime DLL. The deterministic hashing baseline is used until an explicit verified pack is configured."
}
$signingLimit = if ($selfSigned) {
    "- The Authenticode signatures use a self-signed certificate and are not backed by a public CA or timestamp authority. Import ``trust\lawkb-self-signed.cer`` only on a test machine if local trust is required; production signing is still pending."
} else {
    "- The package is unsigned; obtain it through a channel you trust."
}

$readme = [IO.File]::ReadAllText((Join-Path $repo "release\PACKAGE_README.md"), [Text.Encoding]::UTF8)
$readme = $readme.Replace("{{VERSION}}", $Version).Replace("{{PROFILE}}", $Profile).Replace("{{SIGNING_LABEL}}", $signingLabel).Replace("{{SIGNING_DESCRIPTION}}", $signingDescription).Replace("{{SELF_SIGNED_CERTIFICATE_LINE}}", $certificateLine).Replace("{{EMBEDDING_DISCOVERY_NOTE}}", $embeddingDiscoveryNote).Replace("{{SIGNING_LIMIT}}", $signingLimit)
Write-Utf8NoBom (Join-Path $packageDir "README.md") $readme
Copy-Item -LiteralPath (Join-Path $repo "release\THIRD_PARTY_NOTICES.md") -Destination (Join-Path $packageDir "THIRD_PARTY_NOTICES.md")

$components = @()
$components += New-Artifact "lawkb-cli" "binary" $true "bin/lawkb-cli.exe" "MIT" "Offline CLI; uses the adjacent managed worker."
$components += New-Artifact "lawkb-worker" "binary" $true "bin/lawkb-worker.exe" "MIT" "Isolated parser and optional model worker."
$desktopSigningNote = if ($selfSigned) {
    "GPUI desktop build; Authenticode self-signed for local acceptance."
} else {
    "GPUI desktop build; platform signing pending."
}
$components += New-Artifact "lawkb-desktop" "binary" $true "bin/lawkb-desktop.exe" "MIT" $desktopSigningNote
$components += New-Artifact "evidence-policy" "configuration" $true "config/evidence-policy.json" "MIT" "Versioned app-owned evidence-policy tuning resource; replaced when the package is updated."
if ($selfSigned) {
    $components += New-Artifact "self-signed-certificate" "configuration" $false $selfSignedCertificateRelative "Public certificate (self-signed)" "Public certificate for local Authenticode signature inspection and explicit test-machine trust."
}
$components += [ordered]@{
    id = "local-hash-char-ngram-v1"
    kind = "builtin-model"
    required = $true
    builtin = $true
    status = "verified"
    platforms = @("*")
    artifact = $null
    sha256 = $null
    size = $null
    license = "MIT"
    notes = "Deterministic offline hash embedding fallback."
}
$components += [ordered]@{
    id = "lance-ngram-tokenizer"
    kind = "tokenizer"
    required = $true
    builtin = $true
    status = "verified"
    platforms = @("*")
    artifact = $null
    sha256 = $null
    size = $null
    license = "MIT"
    notes = "Built-in LanceDB ngram tokenizer; no dictionary download."
}

$embeddingPackIncluded = $false
if ($hasEmbedding) {
    $embeddingPackRoot = Assert-RegularDirectory ([IO.Path]::GetFullPath($EmbeddingPack)) "embedding pack directory"
    $embeddingManifestSource = Join-Path $embeddingPackRoot "embedding-pack.json"
    $embeddingManifest = Read-JsonFile $embeddingManifestSource "embedding-pack.json"
    if ($embeddingManifest.id -eq "BAAI/bge-small-zh-v1.5" -and $embeddingManifest.version -eq "1.0.0-qdrant-46fbe35f") {
        $supplement = [IO.File]::ReadAllText((Join-Path $repo "docs/licenses/bge-onnxruntime-1.31.0.md"))
        $supplement += "`n`n" + [IO.File]::ReadAllText((Join-Path $repo "docs/licenses/bge-provenance.md"))
        [IO.File]::AppendAllText((Join-Path $packageDir "THIRD_PARTY_NOTICES.md"), "`n`n$supplement", [Text.UTF8Encoding]::new($false))
    }
    if ($embeddingManifest.format_version -ne 1) {
        Fail "embedding-pack.json format_version must be 1"
    }
    foreach ($field in @("id", "version", "license")) {
        if ([string]::IsNullOrWhiteSpace([string]$embeddingManifest.$field)) {
            Fail "embedding-pack.json $field must not be empty"
        }
    }
    if (-not $embeddingManifest.files -or $embeddingManifest.files.Count -eq 0) {
        Fail "embedding-pack.json must declare files"
    }

    $embeddingDestination = Join-Path $packageDir "models\embedding"
    New-Item -ItemType Directory -Path $embeddingDestination -Force | Out-Null
    $embeddingFiles = @()
    $seenEmbeddingPaths = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    foreach ($file in $embeddingManifest.files) {
        $relative = [string]$file.path
        Assert-SafeRelativePath $relative "embedding pack file"
        if (-not $seenEmbeddingPaths.Add($relative)) {
            Fail "embedding-pack.json contains duplicate file: $relative"
        }
        $source = Resolve-ContainedPath $embeddingPackRoot $relative
        Assert-RegularFile $source "embedding pack file $relative" | Out-Null
        $size = [long]$file.size
        $sha = ([string]$file.sha256).ToLowerInvariant()
        if ((Get-Item -LiteralPath $source).Length -ne $size) {
            Fail "embedding pack size mismatch: $relative"
        }
        if ((Get-Sha256 $source) -ne $sha) {
            Fail "embedding pack sha256 mismatch: $relative"
        }
        $destination = Resolve-ContainedPath $embeddingDestination $relative
        $parent = Split-Path -Parent $destination
        if (-not (Test-Path -LiteralPath $parent)) {
            New-Item -ItemType Directory -Path $parent -Force | Out-Null
        }
        Copy-Item -LiteralPath $source -Destination $destination
        $embeddingFiles += [ordered]@{
            path = "models/embedding/$relative"
            sha256 = $sha
            size = $size
        }
    }
    Copy-Item -LiteralPath $embeddingManifestSource -Destination (Join-Path $embeddingDestination "embedding-pack.json")

    $onnxSource = Assert-RegularFile ([IO.Path]::GetFullPath($OnnxRuntimeDll)) "ONNX Runtime DLL"
    Copy-Item -LiteralPath $onnxSource -Destination (Join-Path $binDir "onnxruntime.dll")

    $packComponent = New-Artifact "semantic-embedding-pack" "model-pack" $false "models/embedding/embedding-pack.json" ([string]$embeddingManifest.license) "Explicitly enabled local semantic embedding pack; no runtime download."
    $packComponent["version"] = [string]$embeddingManifest.version
    $packComponent["model_id"] = [string]$embeddingManifest.id
    $packComponent["files"] = $embeddingFiles
    $components += $packComponent

    $onnxDll = Get-Item -LiteralPath $onnxSource
    $onnxVersion = [string]$onnxDll.VersionInfo.FileVersion
    if (-not $onnxVersion) {
        $onnxVersion = "unspecified"
    }
    $onnxComponent = New-Artifact "onnxruntime-cpu" "runtime" $false "bin/onnxruntime.dll" "MIT" "Dynamically loaded ONNX Runtime CPU runtime."
    $onnxComponent["version"] = $onnxVersion
    $components += $onnxComponent
    $embeddingPackIncluded = $true
}

$embeddedModelIncluded = $false
if ($hasEmbedded) {
    $embeddedManifestSource = if ($EmbeddedModelManifest) {
        [IO.Path]::GetFullPath($EmbeddedModelManifest)
    } else {
        [IO.Path]::GetFullPath($EmbeddedModelPath + ".manifest.json")
    }
    $embeddedModelSource = Assert-RegularFile ([IO.Path]::GetFullPath($EmbeddedModelPath)) "embedded model file"
    $embeddedManifest = Read-JsonFile $embeddedManifestSource "embedded model manifest"
    if ($embeddedManifest.format_version -ne 1) {
        Fail "embedded model manifest format_version must be 1"
    }
    if ([string]$embeddedManifest.file -ne [IO.Path]::GetFileName($embeddedModelSource)) {
        Fail "embedded model manifest file does not match selected model"
    }
    if ([string]::IsNullOrWhiteSpace([string]$embeddedManifest.license)) {
        Fail "embedded model manifest license must not be empty"
    }
    if ([long]$embeddedManifest.size_bytes -ne (Get-Item -LiteralPath $embeddedModelSource).Length) {
        Fail "embedded model size mismatch"
    }
    if ((Get-Sha256 $embeddedModelSource) -ne ([string]$embeddedManifest.sha256).ToLowerInvariant()) {
        Fail "embedded model sha256 mismatch"
    }

    $embeddedWorkerSource = Assert-RegularFile ([IO.Path]::GetFullPath($EmbeddedWorkerPath)) "embedded-enabled worker"
    $packagedWorkerPath = Join-Path $binDir "lawkb-worker.exe"
    Copy-Item -LiteralPath $embeddedWorkerSource -Destination $packagedWorkerPath -Force
    $workerComponent = $components | Where-Object { $_.id -eq "lawkb-worker" } | Select-Object -First 1
    $workerComponent["sha256"] = Get-Sha256 $packagedWorkerPath
    $workerComponent["size"] = (Get-Item -LiteralPath $packagedWorkerPath).Length
    $workerComponent["notes"] = "Isolated parser and embedded-llama generation worker."

    $embeddedRuntimeSource = Assert-RegularDirectory ([IO.Path]::GetFullPath($EmbeddedRuntimeDir)) "embedded runtime directory"
    $runtimeDlls = @(Get-ChildItem -LiteralPath $embeddedRuntimeSource -Filter "*.dll" -File | Sort-Object Name)
    if ($runtimeDlls.Count -eq 0) {
        Fail "embedded runtime directory contains no DLLs"
    }
    $hasGgml = $false
    $hasLlama = $false
    $runtimeFiles = @()
    foreach ($dll in $runtimeDlls) {
        if ($dll.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            Fail "embedded runtime DLL must not be a reparse point: $($dll.FullName)"
        }
        if ($dll.Name -like "ggml*.dll") {
            $hasGgml = $true
        }
        if ($dll.Name -like "*llama*.dll") {
            $hasLlama = $true
        }
        Copy-Item -LiteralPath $dll.FullName -Destination (Join-Path $binDir $dll.Name)
        $runtimeFiles += [ordered]@{
            path = "bin/$($dll.Name)"
            sha256 = Get-Sha256 $dll.FullName
            size = $dll.Length
        }
    }
    if (-not $hasGgml -or -not $hasLlama) {
        Fail "embedded runtime directory must include ggml*.dll and *llama*.dll"
    }

    $embeddedDestination = Join-Path $packageDir "models\embedded"
    New-Item -ItemType Directory -Path $embeddedDestination -Force | Out-Null
    $modelFileName = [IO.Path]::GetFileName($embeddedModelSource)
    Copy-Item -LiteralPath $embeddedModelSource -Destination (Join-Path $embeddedDestination $modelFileName)
    $sidecarDestinationName = $modelFileName + ".manifest.json"
    Copy-Item -LiteralPath $embeddedManifestSource -Destination (Join-Path $embeddedDestination $sidecarDestinationName)

    $modelComponent = New-Artifact "embedded-generation-model" "model-pack" $false ("models/embedded/" + $modelFileName) ([string]$embeddedManifest.license) "Requires the embedded-llama-enabled worker and declared runtime DLLs."
    $modelComponent["files"] = @([ordered]@{
        path = "models/embedded/$sidecarDestinationName"
        sha256 = Get-Sha256 (Join-Path $embeddedDestination $sidecarDestinationName)
        size = (Get-Item -LiteralPath (Join-Path $embeddedDestination $sidecarDestinationName)).Length
    })
    $components += $modelComponent

    $runtimeComponent = New-Artifact "embedded-llama-runtime" "runtime" $false ([string]$runtimeFiles[0].path) "MIT OR Apache-2.0" "Native runtime for an embedded-llama-enabled worker."
    $runtimeComponent["files"] = @($runtimeFiles | Select-Object -Skip 1)
    $components += $runtimeComponent
    $embeddedModelIncluded = $true
}

$generatedAt = [DateTimeOffset]::UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ")
$signingStatus = if ($selfSigned) { "self-signed" } else { "unsigned" }
$releaseLabel = "$Version-windows-x64-$Profile-$signingStatus"
$packageManifestFields = [ordered]@{
    name = $packageName
    version = $Version
    profile = $Profile
    platform = "windows-x86_64"
    architecture = "x86_64"
    distribution_policy = "community-self-signed-v1"
    distribution_channel = "community"
    release_artifact = "portable-zip"
    signed = $selfSigned
    signature_status = $(if ($selfSigned) { "self-signed-local-acceptance" } else { "unsigned" })
    notarized = $false
    notarization_status = "not-applicable"
    optional_resources = [ordered]@{
        semantic_embedding_pack = $embeddingPackIncluded
        onnx_runtime = $embeddingPackIncluded
        embedded_generation_model = $embeddedModelIncluded
    }
}
if ($selfSigned) {
    $packageManifestFields["signature_subject"] = [string]$signingEvidence.subject
    $packageManifestFields["signature_thumbprint"] = [string]$signingEvidence.thumbprint
    $packageManifestFields["signature_certificate_sha256"] = [string]$signingEvidence.certificate_sha256
    $packageManifestFields["signature_timestamped"] = $false
    $packageManifestFields["signature_full_chain_trusted"] = $false
}
$manifest = [ordered]@{
    schema_version = 1
    release = $releaseLabel
    generated_at = $generatedAt
    package = $packageManifestFields
    platforms = @([ordered]@{
        id = "windows-x86_64"
        status = "pending"
        evidence = $(if ($selfSigned) {
            "Self-signed Authenticode portable package assembled locally; community policy publishes only the portable ZIP and does not use the NSIS installer."
        } else {
            "Unsigned portable package assembled and verified; community policy publishes only the portable ZIP and does not require Authenticode."
        })
    })
    components = $components
    unresolved_release_inputs = @(
        [ordered]@{
            id = "windows-code-signing"
            status = "excluded"
            blocking_release = $false
            reason = "Community release policy publishes Windows portable ZIP only; Authenticode and the NSIS installer are not public release inputs."
        },
        [ordered]@{
            id = "linux-macos-release-validation"
            status = "pending"
            blocking_release = $true
            reason = "Final clean-machine and cross-platform rollback acceptance are not captured by this Windows package."
        },
        [ordered]@{
            id = "production-embedding-model-pack"
            status = $(if ($embeddingPackIncluded) { "pending" } else { "not-frozen" })
            blocking_release = $true
            reason = "The pack may be included for explicit local use, but final acceptance, redistribution notices, and release approval remain pending."
        },
        [ordered]@{
            id = "embedded-llama-native-validation"
            status = $(if ($embeddedModelIncluded) { "resolved" } else { "excluded" })
            blocking_release = $false
            reason = "Optional embedded generation is included only with an embedded-enabled worker and verified runtime/model files."
        },
        [ordered]@{
            id = "pdf-ocr-pipeline"
            status = "excluded"
            blocking_release = $false
            reason = "PDF support is text-layer only; scanned/image OCR is not included."
        }
    )
}
$manifestJson = $manifest | ConvertTo-Json -Depth 12
Write-Utf8NoBom (Join-Path $packageDir "release-manifest.json") $manifestJson

$verifyOutput = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "verify-release-package.ps1") -PackageDir $packageDir 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) {
    Write-Output $verifyOutput
    Fail "generated package failed verification"
}
Write-Output $verifyOutput.Trim()

if (-not $DoNotZip) {
    if (Test-Path -LiteralPath $zipPath) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    Compress-Archive -LiteralPath $packageDir -DestinationPath $zipPath -CompressionLevel Optimal
    $zipHash = Get-Sha256 $zipPath
    Write-Utf8NoBom ($zipPath + ".sha256") ("{0}  {1}`n" -f $zipHash, [IO.Path]::GetFileName($zipPath))
    Write-Output "zip=$zipPath"
    Write-Output "zip_sha256=$zipHash"
}
Write-Output "package_dir=$packageDir"
Write-Output "release=$releaseLabel"
Write-Output "signature_status=$signingStatus"
if ($selfSigned) {
    Write-Output "signature_subject=$([string]$signingEvidence.subject)"
    Write-Output "signature_thumbprint=$([string]$signingEvidence.thumbprint)"
    Write-Output "signature_certificate_sha256=$([string]$signingEvidence.certificate_sha256)"
}
Write-Output "size_bytes=$((Get-ChildItem -LiteralPath $packageDir -Recurse -File | Measure-Object Length -Sum).Sum)"
