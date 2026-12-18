param(
    [ValidateSet("check", "test", "clippy", "build")]
    [string]$Command = "check",
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$CargoArgs
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

if (-not $env:LIBCLANG_PATH) {
    $llvmBin = "C:\Program Files\LLVM\bin"
    if (Test-Path (Join-Path $llvmBin "libclang.dll")) {
        $env:LIBCLANG_PATH = $llvmBin
    }
}

$rustc = Get-Command rustc.exe -ErrorAction SilentlyContinue
$hostLine = if ($rustc) {
    & $rustc.Source -vV | Select-String -Pattern '^host:' | Select-Object -First 1
} else {
    $null
}
if ($hostLine -and ($hostLine.Line -match 'windows-gnu$')) {
    $gcc = Get-Command gcc.exe -ErrorAction SilentlyContinue
    if (-not $gcc) {
        throw "Windows GNU builds need gcc.exe (WinLibs/MinGW-w64) on PATH."
    }

    $gccInclude = (& $gcc.Source -print-file-name=include).Trim()
    $mingwRoot = Split-Path (Split-Path $gcc.Source -Parent) -Parent
    $sysInclude = Join-Path $mingwRoot "x86_64-w64-mingw32\include"
    if (-not (Test-Path $gccInclude) -or -not (Test-Path $sysInclude)) {
        throw "Could not resolve the MinGW C include directories from $($gcc.Source)."
    }

    # bindgen runs LLVM Clang and does not inherit GCC's implicit search paths.
    if (-not $env:BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu) {
        $env:BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu =
            "-isystem `"$gccInclude`" -isystem `"$sysInclude`""
    }

    # llama.cpp's vendored cpp-httplib requires the Windows 10 API level.
    foreach ($name in @("CMAKE_CXX_FLAGS_RELEASE", "CMAKE_C_FLAGS_RELEASE")) {
        $value = [Environment]::GetEnvironmentVariable($name, "Process")
        if (-not $value) {
            $envValue = "-O3 -DNDEBUG -D_WIN32_WINNT=0x0A00 -DWINVER=0x0A00"
            [Environment]::SetEnvironmentVariable($name, $envValue, "Process")
        }
    }

    # The crate's static archive list is not wrapped in a GNU linker group, so
    # llama/ggml references can be discarded before their providers are seen.
    # Its supported shared build avoids that ordering failure and publishes the
    # runtime DLLs beside test and release binaries.
    if (-not $env:LLAMA_BUILD_SHARED_LIBS) {
        $env:LLAMA_BUILD_SHARED_LIBS = "1"
    }
}

if (-not $env:LIBCLANG_PATH) {
    throw "LIBCLANG_PATH is not set and libclang.dll was not found at C:\Program Files\LLVM\bin."
}

function Get-LlamaDllDirectories {
    $directories = @()
    foreach ($profile in @("debug", "release")) {
        $root = Join-Path $repo "target\$profile\build\llama-cpp-sys-2"
        if (Test-Path $root) {
            foreach ($build in Get-ChildItem $root -Directory) {
                $bin = Join-Path $build.FullName "out\bin"
                if (Test-Path $bin) {
                    $directories += $bin
                }
            }
        }
    }
    return $directories
}

function Publish-LlamaRuntimeDlls {
    foreach ($profile in @("debug", "release")) {
        $destination = Join-Path $repo "target\$profile"
        if (-not (Test-Path $destination)) {
            continue
        }
        $buildRoot = Join-Path $destination "build\llama-cpp-sys-2"
        if (-not (Test-Path $buildRoot)) {
            continue
        }
        foreach ($build in Get-ChildItem $buildRoot -Directory) {
            $bin = Join-Path $build.FullName "out\bin"
            if (Test-Path $bin) {
                Get-ChildItem $bin -Filter "*.dll" | Copy-Item -Destination $destination -Force
            }
        }
    }
}

function Add-LlamaDllPath {
    $directories = @(Get-LlamaDllDirectories)
    if ($directories.Count -gt 0) {
        $env:PATH = ($directories -join [IO.Path]::PathSeparator) +
            [IO.Path]::PathSeparator + $env:PATH
    }
}

$arguments = @($Command, "-p", "lawkb-worker", "--features", "embedded-llama")
if ($Command -ne "build") {
    $arguments += "--all-targets"
}
if ($Command -eq "clippy") {
    $arguments += @("--", "-D", "warnings")
}
$arguments += $CargoArgs

Push-Location $repo
try {
    if ($Command -eq "test") {
        # Compile first, then expose the freshly built native DLL directory to
        # the Windows loader for the actual test process.
        $compileArguments = @(
            "test", "-p", "lawkb-worker", "--features", "embedded-llama",
            "--all-targets", "--no-run"
        )
        & cargo @compileArguments
        if ($LASTEXITCODE -ne 0) {
            exit $LASTEXITCODE
        }
        Publish-LlamaRuntimeDlls
        Add-LlamaDllPath
    }

    & cargo @arguments
    $result = $LASTEXITCODE
    if ($result -eq 0 -and $Command -eq "build") {
        Publish-LlamaRuntimeDlls
    }
    exit $result
} finally {
    Pop-Location
}
