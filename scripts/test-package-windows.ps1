$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

function Write-Utf8NoBom([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Invoke-NativeAllowFailure([string]$FilePath, [string[]]$Arguments) {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $output = & $FilePath @Arguments 2>&1 | Out-String
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }
    return [pscustomobject]@{ Code = $code; Output = $output }
}

$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ("lawkb-package-smoke-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempRoot | Out-Null

try {
    $inputs = Join-Path $tempRoot "inputs"
    $outputRoot = Join-Path $tempRoot "dist"
    $embeddingPack = Join-Path $inputs "embedding-pack"
    $embeddedRuntime = Join-Path $inputs "embedded-runtime"
    foreach ($directory in @($inputs, $embeddingPack, $embeddedRuntime)) {
        New-Item -ItemType Directory -Path $directory -Force | Out-Null
    }

    foreach ($name in @("cli.exe", "worker.exe", "desktop.exe")) {
        [IO.File]::WriteAllBytes(
            (Join-Path $inputs $name),
            [Text.Encoding]::UTF8.GetBytes("packaging-smoke-fixture-$name")
        )
    }

    $embeddingModel = Join-Path $embeddingPack "model.onnx"
    $embeddingTokenizer = Join-Path $embeddingPack "tokenizer.json"
    [IO.File]::WriteAllBytes($embeddingModel, [Text.Encoding]::UTF8.GetBytes("dummy-onnx-model"))
    [IO.File]::WriteAllBytes($embeddingTokenizer, [Text.Encoding]::UTF8.GetBytes("dummy-tokenizer"))
    $embeddingManifest = [ordered]@{
        format_version = 1
        id = "smoke/dummy-embedding"
        version = "1.0.0-smoke"
        dimension = 8
        max_input_tokens = 512
        preprocessing = "smoke"
        runtime = "fastembed-ort-dynamic"
        license = "MIT"
        files = @(
            [ordered]@{
                path = "model.onnx"
                sha256 = Get-Sha256 $embeddingModel
                size = (Get-Item -LiteralPath $embeddingModel).Length
            },
            [ordered]@{
                path = "tokenizer.json"
                sha256 = Get-Sha256 $embeddingTokenizer
                size = (Get-Item -LiteralPath $embeddingTokenizer).Length
            }
        )
    }
    Write-Utf8NoBom (Join-Path $embeddingPack "embedding-pack.json") ($embeddingManifest | ConvertTo-Json -Depth 8)

    $onnxDll = Join-Path $inputs "onnxruntime.dll"
    [IO.File]::WriteAllBytes($onnxDll, [Text.Encoding]::UTF8.GetBytes("dummy-onnxruntime"))

    $embeddedWorker = Join-Path $inputs "embedded-worker.exe"
    $embeddedModel = Join-Path $inputs "tiny-dummy.gguf"
    $embeddedManifestPath = $embeddedModel + ".manifest.json"
    [IO.File]::WriteAllBytes($embeddedWorker, [Text.Encoding]::UTF8.GetBytes("dummy-embedded-worker"))
    [IO.File]::WriteAllBytes($embeddedModel, [Text.Encoding]::UTF8.GetBytes("GGUF-smoke-fixture"))
    [IO.File]::WriteAllBytes((Join-Path $embeddedRuntime "ggml-base.dll"), [Text.Encoding]::UTF8.GetBytes("dummy-ggml"))
    [IO.File]::WriteAllBytes((Join-Path $embeddedRuntime "libllama.dll"), [Text.Encoding]::UTF8.GetBytes("dummy-llama"))
    $embeddedManifest = [ordered]@{
        format_version = 1
        model_id = "smoke/tiny-dummy"
        file = "tiny-dummy.gguf"
        sha256 = Get-Sha256 $embeddedModel
        size_bytes = (Get-Item -LiteralPath $embeddedModel).Length
        license = "Apache-2.0"
        context_size = 512
        max_tokens = 32
        quantization = "Q4_K_M"
    }
    Write-Utf8NoBom $embeddedManifestPath ($embeddedManifest | ConvertTo-Json -Depth 6)

    $packageScript = Join-Path $PSScriptRoot "package-windows.ps1"
    $verifyScript = Join-Path $PSScriptRoot "verify-release-package.ps1"
    $packResult = Invoke-NativeAllowFailure "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $packageScript,
        "-Version", "0.1.0",
        "-Profile", "debug",
        "-SkipBuild",
        "-OutputRoot", $outputRoot,
        "-CliPath", (Join-Path $inputs "cli.exe"),
        "-WorkerPath", (Join-Path $inputs "worker.exe"),
        "-DesktopPath", (Join-Path $inputs "desktop.exe"),
        "-EmbeddingPack", $embeddingPack,
        "-OnnxRuntimeDll", $onnxDll,
        "-EmbeddedModelPath", $embeddedModel,
        "-EmbeddedModelManifest", $embeddedManifestPath,
        "-EmbeddedWorkerPath", $embeddedWorker,
        "-EmbeddedRuntimeDir", $embeddedRuntime,
        "-ProjectLicenseFile", (Join-Path $repo "LICENSE")
    )
    if ($packResult.Code -ne 0) {
        throw "package script failed:`n$($packResult.Output)"
    }

    $packageDir = Join-Path $outputRoot "lawkb-v0.1.0-windows-x64"
    $zipPath = $packageDir + ".zip"
    foreach ($required in @(
        "release-manifest.json",
        "README.md",
        "LICENSE",
        "THIRD_PARTY_NOTICES.md",
        "verify-package.ps1",
        "config/evidence-policy.json",
        "bin/lawkb-cli.exe",
        "bin/lawkb-worker.exe",
        "bin/lawkb-desktop.exe",
        "bin/onnxruntime.dll",
        "models/embedding/embedding-pack.json",
        "models/embedded/tiny-dummy.gguf"
    )) {
        if (-not (Test-Path -LiteralPath (Join-Path $packageDir ($required -replace "/", "\")))) {
            throw "package is missing $required"
        }
    }
    if (-not (Test-Path -LiteralPath $zipPath)) {
        throw "package zip was not created"
    }
    if (-not (Test-Path -LiteralPath ($zipPath + ".sha256"))) {
        throw "zip checksum sidecar was not created"
    }
    $expectedZipLine = "{0}  {1}" -f (Get-Sha256 $zipPath), [IO.Path]::GetFileName($zipPath)
    $actualZipLine = [IO.File]::ReadAllText($zipPath + ".sha256", [Text.Encoding]::UTF8).Trim()
    if ($actualZipLine -ne $expectedZipLine) {
        throw "zip checksum sidecar does not match the archive"
    }

    $manifest = ([IO.File]::ReadAllText((Join-Path $packageDir "release-manifest.json"), [Text.Encoding]::UTF8) | ConvertFrom-Json)
    if (-not $manifest.package.optional_resources.semantic_embedding_pack -or
        -not $manifest.package.optional_resources.onnx_runtime -or
        -not $manifest.package.optional_resources.embedded_generation_model) {
        throw "optional resource flags were not recorded"
    }
    if ($manifest.package.signed) {
        throw "development package must not be marked signed"
    }

    $verified = Invoke-NativeAllowFailure "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $verifyScript,
        "-PackageDir", $packageDir
    )
    if ($verified.Code -ne 0) {
        throw "fresh package failed verification:`n$($verified.Output)"
    }

    $expanded = Join-Path $tempRoot "expanded"
    Expand-Archive -LiteralPath $zipPath -DestinationPath $expanded -Force
    $expandedPackage = Join-Path $expanded "lawkb-v0.1.0-windows-x64"
    $expandedVerified = Invoke-NativeAllowFailure "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $verifyScript,
        "-PackageDir", $expandedPackage
    )
    if ($expandedVerified.Code -ne 0) {
        throw "expanded archive failed verification:`n$($expandedVerified.Output)"
    }

    $python = Get-Command python.exe -ErrorAction SilentlyContinue
    if ($python) {
        $manifestCheck = Invoke-NativeAllowFailure $python.Source @(
            (Join-Path $repo "tools\check_release_manifest.py"),
            (Join-Path $packageDir "release-manifest.json"),
            "--root", $packageDir,
            "--mode", "development"
        )
        if ($manifestCheck.Code -ne 0) {
            throw "release manifest checker rejected development package:`n$($manifestCheck.Output)"
        }
        $communityCheck = Invoke-NativeAllowFailure $python.Source @(
            (Join-Path $repo "tools\verify_release_package.py"),
            $packageDir,
            "--mode",
            "community"
        )
        if ($communityCheck.Code -ne 0) {
            throw "community verifier rejected Windows portable package:`n$($communityCheck.Output)"
        }
    }

    $tampered = Join-Path $tempRoot "tampered"
    Copy-Item -LiteralPath $packageDir -Destination $tampered -Recurse
    [IO.File]::AppendAllText(
        (Join-Path $tampered "bin\lawkb-cli.exe"),
        "tamper",
        [Text.Encoding]::UTF8
    )
    $tamperedResult = Invoke-NativeAllowFailure "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $verifyScript,
        "-PackageDir", $tampered
    )
    if ($tamperedResult.Code -eq 0) {
        throw "tampered binary was not rejected"
    }

    $rogue = Join-Path $tempRoot "rogue"
    Copy-Item -LiteralPath $packageDir -Destination $rogue -Recurse
    Write-Utf8NoBom (Join-Path $rogue "models\rogue.bin") "undeclared-model"
    $rogueResult = Invoke-NativeAllowFailure "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $verifyScript,
        "-PackageDir", $rogue
    )
    if ($rogueResult.Code -eq 0) {
        throw "undeclared model file was not rejected"
    }

    Write-Output "package smoke tests passed"
} finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
