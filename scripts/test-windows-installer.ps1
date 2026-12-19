param(
    [string]$MakensisPath = ""
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

function Fail([string]$Message) {
    throw "Windows installer test failed: $Message"
}

function Invoke-Native([string]$FilePath, [string[]]$Arguments) {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $output = & $FilePath @Arguments 2>&1 | Out-String
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }
    return [pscustomobject]@{
        Code = $code
        Output = $output
    }
}

$makensisCandidates = @(
    $MakensisPath,
    $env:MAKENSIS_PATH,
    "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
    "$env:ProgramFiles\NSIS\makensis.exe"
)
$makensis = $makensisCandidates |
    Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } |
    Select-Object -First 1
if (-not $makensis) {
    Fail "NSIS makensis.exe is unavailable; install NSIS.NSIS before running this smoke"
}

$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ("lawkb-installer-test-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempRoot | Out-Null
try {
    $inputs = Join-Path $tempRoot "inputs"
    $dist = Join-Path $tempRoot "dist"
    New-Item -ItemType Directory -Path $inputs | Out-Null
    foreach ($name in @("cli.exe", "worker.exe", "desktop.exe")) {
        [IO.File]::WriteAllText(
            (Join-Path $inputs $name),
            "installer-smoke-fixture-$name",
            (New-Object System.Text.UTF8Encoding($false))
        )
    }

    $packageResult = Invoke-Native "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", (Join-Path $PSScriptRoot "package-windows.ps1"),
        "-Version", "0.1.0",
        "-Profile", "debug",
        "-SkipBuild",
        "-OutputRoot", $dist,
        "-CliPath", (Join-Path $inputs "cli.exe"),
        "-WorkerPath", (Join-Path $inputs "worker.exe"),
        "-DesktopPath", (Join-Path $inputs "desktop.exe")
    )
    if ($packageResult.Code -ne 0) {
        Fail "could not build fixture package:`n$($packageResult.Output)"
    }
    $packageDir = Join-Path $dist "lawkb-v0.1.0-windows-x64"
    $buildInstaller = Join-Path $PSScriptRoot "build-windows-installer.ps1"

    $tampered = Join-Path $tempRoot "tampered"
    Copy-Item -LiteralPath $packageDir -Destination $tampered -Recurse
    [IO.File]::WriteAllText((Join-Path $tampered "rogue.txt"), "undeclared")
    $rejected = Invoke-Native "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $buildInstaller,
        "-PackageDir", $tampered,
        "-Version", "0.1.0",
        "-OutputDir", (Join-Path $tempRoot "rejected-output"),
        "-MakensisPath", $makensis,
        "-AllowUnsignedPackage",
        "-NoShortcuts"
    )
    if ($rejected.Code -eq 0) {
        Fail "installer builder accepted a tampered package"
    }
    if (($rejected.Output -notmatch "undeclared") -and ($rejected.Output -notmatch "verification")) {
        Fail "tamper rejection did not explain package verification failure:`n$($rejected.Output)"
    }

    $mismatch = Invoke-Native "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $buildInstaller,
        "-PackageDir", $packageDir,
        "-Version", "9.9.9",
        "-OutputDir", (Join-Path $tempRoot "mismatch-output"),
        "-MakensisPath", $makensis,
        "-AllowUnsignedPackage",
        "-NoShortcuts"
    )
    if ($mismatch.Code -eq 0) {
        Fail "installer builder accepted a mismatched version"
    }

    $installerResult = Invoke-Native "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", $buildInstaller,
        "-PackageDir", $packageDir,
        "-Version", "0.1.0",
        "-OutputDir", $dist,
        "-MakensisPath", $makensis,
        "-AllowUnsignedPackage",
        "-NoShortcuts"
    )
    if ($installerResult.Code -ne 0) {
        Fail "could not build unsigned fixture installer:`n$($installerResult.Output)"
    }
    $installer = Join-Path $dist "lawkb-v0.1.0-windows-x64-setup.exe"
    $metadata = [IO.File]::ReadAllText("$installer.manifest.json", [Text.Encoding]::UTF8) | ConvertFrom-Json
    if ($metadata.installer.signed -ne $false -or
        [int]$metadata.payload.file_count -lt 8 -or
        $metadata.payload.package_signed -ne $false) {
        Fail "installer metadata does not describe the unsigned fixture payload"
    }
    if ((Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant() -ne
        [string]$metadata.installer.sha256) {
        Fail "installer SHA-256 metadata mismatch"
    }

    $installRoot = Join-Path $tempRoot "install"
    New-Item -ItemType Directory -Path $installRoot | Out-Null
    $sentinel = Join-Path $installRoot "workspace-sentinel.txt"
    [IO.File]::WriteAllText($sentinel, "preserve-user-data")
    $install = Start-Process -FilePath $installer -ArgumentList @("/S", "/D=$installRoot") -PassThru -Wait
    if ($install.ExitCode -ne 0) {
        Fail "silent install failed with exit $($install.ExitCode)"
    }
    $installedApp = Join-Path $installRoot "app"
    $verified = Invoke-Native "powershell.exe" @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", (Join-Path $installedApp "verify-package.ps1"),
        "-PackageDir", $installedApp
    )
    if ($verified.Code -ne 0) {
        Fail "installed payload failed package verification:`n$($verified.Output)"
    }

    $uninstaller = Join-Path $installRoot "uninstall.exe"
    if (-not (Test-Path -LiteralPath $uninstaller)) {
        Fail "installer did not write uninstall.exe"
    }
    $uninstall = Start-Process -FilePath $uninstaller -ArgumentList @("/S") -PassThru -Wait
    Start-Sleep -Seconds 2
    if ($uninstall.ExitCode -ne 0) {
        Fail "silent uninstall failed with exit $($uninstall.ExitCode)"
    }
    if (Test-Path -LiteralPath $installedApp) {
        Fail "uninstaller left the application payload directory"
    }
    if (-not (Test-Path -LiteralPath $sentinel)) {
        Fail "uninstaller removed a user sentinel outside the app subdirectory"
    }
    Write-Output "Windows installer smoke tests passed"
} finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
