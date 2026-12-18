param(
    [switch]$Release,
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$CargoArgs
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

if (-not $env:GPUI_FXC_PATH) {
    $dxc = Get-Command dxc.exe -ErrorAction SilentlyContinue
    if ($dxc) {
        $env:GPUI_FXC_PATH = $dxc.Source
    } elseif (Test-Path "C:\tools\dxc\bin\x64\dxc.exe") {
        # Common machine-wide install used by the development environment.
        $env:GPUI_FXC_PATH = "C:\tools\dxc\bin\x64\dxc.exe"
    }
}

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

