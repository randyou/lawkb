param(
    [switch]$Release,
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$CargoArgs
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

function Resolve-Fxc {
    if ($env:GPUI_FXC_PATH) {
        $configured = $env:GPUI_FXC_PATH
        if ([IO.Path]::GetFileName($configured) -ieq "dxc.exe") {
            throw "GPUI_FXC_PATH points to dxc.exe. DXC emits DXIL, but GPUI's D3D11 renderer requires DXBC from Microsoft fxc.exe."
        }
        if (Test-Path -LiteralPath $configured -PathType Leaf) {
            return (Resolve-Path -LiteralPath $configured).Path
        }
        throw "GPUI_FXC_PATH does not exist: $configured"
    }

    $candidates = @()
    $command = Get-Command fxc.exe -ErrorAction SilentlyContinue
    if ($command) {
        $candidates += $command.Source
    }
    foreach ($root in @(
        "${env:ProgramFiles(x86)}\Windows Kits\10\bin",
        "$env:ProgramFiles\Windows Kits\10\bin"
    )) {
        if ($root -and (Test-Path -LiteralPath $root)) {
            $candidates += Get-ChildItem -LiteralPath $root -Filter fxc.exe -Recurse -ErrorAction SilentlyContinue |
                Where-Object { $_.Directory.Name -ieq "x64" } |
                Sort-Object FullName -Descending |
                Select-Object -ExpandProperty FullName
        }
    }
    # Optional local extraction of Microsoft's official Windows SDK NuGet
    # package; never commit or redistribute the proprietary tool binary.
    $localRoot = Join-Path $repo ".tmp\windows-sdk-cpp\fxc"
    if (Test-Path -LiteralPath $localRoot) {
        $candidates += Get-ChildItem -LiteralPath $localRoot -Filter fxc.exe -Recurse -ErrorAction SilentlyContinue |
            Where-Object { $_.Directory.Name -ieq "x64" } |
            Sort-Object FullName -Descending |
            Select-Object -ExpandProperty FullName
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    throw "Microsoft fxc.exe was not found. Install the Windows SDK or set GPUI_FXC_PATH to an x64 fxc.exe; dxc.exe is not runtime-compatible with GPUI's D3D11 shaders."
}

$env:GPUI_FXC_PATH = Resolve-Fxc
Write-Host "Using FXC: $env:GPUI_FXC_PATH"

$arguments = @("build", "-p", "lawkb-desktop", "--features", "gpui-ui")
if ($Release) {
    $arguments += "--release"
}
$arguments += $CargoArgs

Push-Location $repo
try {
    & cargo @arguments
    exit $LASTEXITCODE
} finally {
    Pop-Location
}

