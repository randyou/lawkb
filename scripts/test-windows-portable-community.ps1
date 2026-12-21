param(
    [string]$ZipPath = "",
    [string]$PackageDir = "",
    [string]$EvidencePath = "",
    [string]$DiagnosticsDir = "",
    [switch]$AllowUnavailableDesktop,
    [switch]$RequireBge,
    [switch]$KeepWorkDir
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$windowsRoot = $env:SystemRoot
$powerShell = Join-Path $windowsRoot "System32\WindowsPowerShell\v1.0\powershell.exe"
$probeSource = Join-Path $PSScriptRoot "windows-clean-profile-probe.cs"
$fixtureSource = Join-Path $repo "tests\fixtures\windows-clean-profile\labour-contract-law.md"
$querySource = Join-Path $repo "tests\fixtures\windows-clean-profile\query.txt"
$expectedPhraseSource = Join-Path $repo "tests\fixtures\windows-clean-profile\expected-phrase.txt"

function Write-Utf8NoBom([string]$Path, [string]$Text) {
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}
function Get-Sha256([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Fail([string]$Message) { throw "Windows portable community smoke failed: $Message" }
function Assert-True([bool]$Condition, [string]$Message) { if (-not $Condition) { Fail $Message } }

function Invoke-Captured([string]$Name, [string]$FilePath, [string[]]$Arguments, [System.Collections.ArrayList]$Commands) {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try { $output = & $FilePath @Arguments 2>&1 | Out-String; $code = $LASTEXITCODE }
    finally { $ErrorActionPreference = $previous }
    $logPath = Join-Path $script:diagnosticsDir ($Name + ".log")
    Write-Utf8NoBom $logPath $output
    [void]$Commands.Add([ordered]@{
        name = $Name
        executable = [IO.Path]::GetFileName($FilePath)
        arguments = @($Arguments | ForEach-Object { ([string]$_).Replace($script:workRoot, "<work-root>") })
        exit_code = $code
        output_file = [IO.Path]::GetFileName($logPath)
        output_sha256 = Get-Sha256 $logPath
    })
    if ($code -ne 0) { Fail "$Name exited with code $code`n$output" }
    return [pscustomobject]@{ Code = $code; Output = $output; LogPath = $logPath }
}

function Wait-Until([scriptblock]$Condition, [int]$TimeoutSeconds) {
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) { return $true }
        Start-Sleep -Milliseconds 100
    }
    return $false
}

function Stop-PortableProcesses([string]$Root) {
    $fullRoot = [IO.Path]::GetFullPath($Root).TrimEnd("\") + "\"
    foreach ($name in @("lawkb-desktop", "lawkb-cli", "lawkb-worker")) {
        foreach ($process in @(Get-Process -Name $name -ErrorAction SilentlyContinue)) {
            try {
                if ($process.Path -and [IO.Path]::GetFullPath($process.Path).StartsWith($fullRoot, [StringComparison]::OrdinalIgnoreCase)) {
                    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
                    [void]$process.WaitForExit(5000)
                }
            } catch { }
        }
    }
}

Assert-True ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) "this smoke only runs on Windows"
foreach ($source in @($probeSource, $fixtureSource, $querySource, $expectedPhraseSource)) {
    Assert-True (Test-Path -LiteralPath $source -PathType Leaf) "required source is missing: $source"
}
if (-not $PackageDir -and $ZipPath) {
    $PackageDir = Join-Path ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($ZipPath))) ([IO.Path]::GetFileNameWithoutExtension($ZipPath))
}
if (-not $ZipPath -and $PackageDir) { $ZipPath = $PackageDir.TrimEnd("\") + ".zip" }
Assert-True (-not [string]::IsNullOrWhiteSpace($ZipPath)) "pass -ZipPath or -PackageDir"
Assert-True (Test-Path -LiteralPath $ZipPath -PathType Leaf) "portable ZIP is missing: $ZipPath"
$zip = (Resolve-Path -LiteralPath $ZipPath).Path
Assert-True ([IO.Path]::GetExtension($zip).Equals(".zip", [StringComparison]::OrdinalIgnoreCase)) "portable artifact must be a .zip"
$zipHash = Get-Sha256 $zip
$sidecar = $zip + ".sha256"
Assert-True (Test-Path -LiteralPath $sidecar -PathType Leaf) "portable ZIP SHA-256 sidecar is missing"
$sidecarHash = ([IO.File]::ReadAllText($sidecar).Trim() -split "\s+")[0].ToLowerInvariant()
Assert-True ($zipHash -eq $sidecarHash) "portable ZIP SHA-256 does not match its sidecar"

$workRoot = Join-Path ([IO.Path]::GetTempPath()) ("lawkb-port-" + [Guid]::NewGuid().ToString("N"))
$extractRoot = Join-Path $workRoot "extracted"
$profileRoot = Join-Path $workRoot "profile"
$profileHome = Join-Path $profileRoot "home"
$profileLocal = Join-Path $profileRoot "local"
$profileRoaming = Join-Path $profileRoot "roaming"
$profileTemp = Join-Path $profileRoot "temp"
$profileDocuments = Join-Path $profileHome "Documents"
$profileConfig = Join-Path $profileRoaming "LawKB"
if (-not $DiagnosticsDir) { $DiagnosticsDir = Join-Path $workRoot "diagnostics" }
$diagnosticsDir = [IO.Path]::GetFullPath($DiagnosticsDir)
New-Item -ItemType Directory -Force -Path $diagnosticsDir | Out-Null
if (-not $EvidencePath) { $EvidencePath = Join-Path $diagnosticsDir "windows-portable-community-evidence.json" }
$evidenceFullPath = [IO.Path]::GetFullPath($EvidencePath)
$startupLog = Join-Path $diagnosticsDir "desktop-startup.log"
$lockOverride = Join-Path $diagnosticsDir "desktop-instance.lock"

$evidence = [ordered]@{
    schema_version = 1
    scope = "community-portable-zip-runner"
    date_utc = [DateTime]::UtcNow.ToString("o")
    result = "running"
    artifact = [ordered]@{ name = [IO.Path]::GetFileName($zip); size_bytes = (Get-Item -LiteralPath $zip).Length; sha256 = $zipHash; sidecar_matches = $true }
    expected_policy = [ordered]@{ id = "community-self-signed-v1"; release_artifact = "portable-zip"; signed = $false; nsis_published = $false; optional_bge_ort_included = [bool]$RequireBge }
    environment = [ordered]@{ path = "$windowsRoot\System32;$windowsRoot"; isolated_profile = $true; development_tools_visible = @(); overrides_absent = $true }
    package = [ordered]@{}
    cli = [ordered]@{ commands = (New-Object System.Collections.ArrayList) }
    desktop = [ordered]@{}
    limits = @(
        "This smoke validates the published portable ZIP in an isolated temporary profile on a runner; it is not a substitute for the remaining cross-platform clean-machine matrix.",
        $(if ($RequireBge) { "The portable ZIP must use bundled BGE and ONNX Runtime." } else { "This minimal ZIP uses deterministic local-hash-char-ngram-v1." }),
        "Windows community releases are unsigned portable ZIPs; Authenticode, notarization, and NSIS are not release inputs."
    )
}

$desktopProcess = $null
$failed = $null
$commands = [System.Collections.ArrayList]::new()
$evidence.cli.commands = $commands
$originalEnv = @{}
$variablesToSet = @("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "PATH", "LAWKB_CONFIG_DIR", "LAWKB_DESKTOP_STARTUP_LOG", "LAWKB_DESKTOP_INSTANCE_LOCK")
$variablesToRemove = @("LAWKB_WORKER_BIN", "LAWKB_EMBEDDING_PACK", "LAWKB_EVIDENCE_POLICY", "ORT_DYLIB_PATH", "GPUI_FXC_PATH", "CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "PYTHONHOME", "PYTHONPATH", "VIRTUAL_ENV")
foreach ($name in @($variablesToSet + $variablesToRemove)) { $originalEnv[$name] = [Environment]::GetEnvironmentVariable($name, "Process") }

try {
    New-Item -ItemType Directory -Force -Path $extractRoot | Out-Null
    Expand-Archive -LiteralPath $zip -DestinationPath $extractRoot
    $package = @(Get-ChildItem -LiteralPath $extractRoot -Directory |
        Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName "release-manifest.json") } |
        Select-Object -First 1)
    Assert-True ($package.Count -eq 1) "portable ZIP did not contain exactly one package directory"
    $packageDir = $package[0].FullName
    if ($PackageDir) {
        Assert-True ([IO.Path]::GetFullPath($PackageDir).Equals([IO.Path]::GetFullPath($packageDir), [StringComparison]::OrdinalIgnoreCase)) "PackageDir does not match the ZIP content"
    }
    $manifest = [IO.File]::ReadAllText((Join-Path $packageDir "release-manifest.json"), [Text.Encoding]::UTF8) | ConvertFrom-Json
    Assert-True ($manifest.package.distribution_policy -eq "community-self-signed-v1") "manifest distribution policy is wrong"
    Assert-True ($manifest.package.release_artifact -eq "portable-zip") "manifest artifact is not portable-zip"
    Assert-True ($manifest.package.signed -eq $false) "Windows portable ZIP must be unsigned"
    Assert-True ($manifest.package.signature_status -eq "unsigned") "Windows portable ZIP signature status is wrong"
    foreach ($resource in @("semantic_embedding_pack", "onnx_runtime")) {
        Assert-True ($manifest.package.optional_resources.$resource -eq [bool]$RequireBge) "unexpected resource flag: $resource"
    }
    foreach ($component in @("semantic-embedding-pack", "onnxruntime-cpu")) {
        $count = @($manifest.components | Where-Object { $_.id -eq $component }).Count
        Assert-True ($count -eq [int][bool]$RequireBge) "unexpected component count: $component"
    }
    $evidence.package = [ordered]@{
        name = [string]$manifest.package.name
        version = [string]$manifest.package.version
        platform = [string]$manifest.package.platform
        distribution_policy = [string]$manifest.package.distribution_policy
        release_artifact = [string]$manifest.package.release_artifact
        signed = [bool]$manifest.package.signed
        signature_status = [string]$manifest.package.signature_status
        component_count = @($manifest.components).Count
        optional_bge_ort_included = @($manifest.components | Where-Object { $_.id -in @("semantic-embedding-pack", "onnxruntime-cpu") }).Count -gt 0
    }

    $verifier = Join-Path $packageDir "verify-package.ps1"
    Assert-True (Test-Path -LiteralPath $verifier -PathType Leaf) "package is missing verify-package.ps1"
    [void](Invoke-Captured "extracted-package-powershell-verifier" $powerShell @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $verifier, "-PackageDir", $packageDir) $commands)
    $evidence.package.powershell_verifier_passed = $true
    $python = Get-Command python.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($python) {
        [void](Invoke-Captured "extracted-package-community-verifier" $python.Source @((Join-Path $repo "tools\verify_release_package.py"), $packageDir, "--mode", "community") $commands)
        $evidence.package.python_community_verifier_passed = $true
    } else { $evidence.package.python_community_verifier_passed = $false }

    foreach ($directory in @($profileHome, $profileLocal, $profileRoaming, $profileTemp, $profileDocuments, $profileConfig)) {
        New-Item -ItemType Directory -Force -Path $directory | Out-Null
    }
    $env:USERPROFILE = $profileHome
    $env:HOME = $profileHome
    $env:APPDATA = $profileRoaming
    $env:LOCALAPPDATA = $profileLocal
    $env:TEMP = $profileTemp
    $env:TMP = $profileTemp
    $env:PATH = "$windowsRoot\System32;$windowsRoot"
    $env:LAWKB_CONFIG_DIR = $profileConfig
    $env:LAWKB_DESKTOP_STARTUP_LOG = $startupLog
    $env:LAWKB_DESKTOP_INSTANCE_LOCK = $lockOverride
    foreach ($name in $variablesToRemove) { [Environment]::SetEnvironmentVariable($name, $null, "Process") }

    $visibleTools = @()
    foreach ($tool in @("cargo.exe", "rustc.exe", "fxc.exe", "python.exe", "python3.exe", "git.exe")) {
        $found = Get-Command $tool -ErrorAction SilentlyContinue | Where-Object { $_.CommandType -eq "Application" } | Select-Object -First 1
        if ($found) { $visibleTools += $found.Source }
    }
    $evidence.environment.development_tools_visible = @($visibleTools)
    Assert-True ($visibleTools.Count -eq 0) ("development tools remain visible in child PATH: " + ($visibleTools -join ", "))
    Assert-True (-not (Test-Path Env:LAWKB_WORKER_BIN)) "worker override remained set"
    Assert-True (-not (Test-Path Env:LAWKB_EMBEDDING_PACK)) "embedding override remained set"
    Assert-True (-not (Test-Path Env:ORT_DYLIB_PATH)) "ORT override remained set"

    $binDirectory = Join-Path $packageDir "bin"
    $cli = Join-Path $binDirectory "lawkb-cli.exe"
    $worker = Join-Path $binDirectory "lawkb-worker.exe"
    $desktop = Join-Path $binDirectory "lawkb-desktop.exe"
    foreach ($required in @($cli, $worker, $desktop)) { Assert-True (Test-Path -LiteralPath $required -PathType Leaf) "package is missing $required" }

    $workspace = Join-Path $profileDocuments "workspace"
    $restoredWorkspace = Join-Path $profileDocuments "restored-workspace"
    $backupDirectory = Join-Path $profileDocuments "authority-backup"
    $fixture = Join-Path $profileDocuments "labour-contract-law.md"
    $query = ([IO.File]::ReadAllText($querySource, [Text.Encoding]::UTF8)).Trim()
    $expectedPhrase = ([IO.File]::ReadAllText($expectedPhraseSource, [Text.Encoding]::UTF8)).Trim()
    Write-Utf8NoBom $fixture ([IO.File]::ReadAllText($fixtureSource, [Text.Encoding]::UTF8))
    Push-Location $profileDocuments
    try {
        [void](Invoke-Captured "cli-init" $cli @("--workspace", $workspace, "init") $commands)
        $import = Invoke-Captured "cli-import-index" $cli @(
            "--workspace", $workspace, "import", $fixture,
            "--title", "Labour Contract Law (community portable smoke)",
            "--kind", "regulation", "--source-id", "community-portable-smoke",
            "--external-version-id", "2026-12-19", "--status", "effective",
            "--effective-from", "2020-01-01", "--effective-to", "2099-12-31",
            "--jurisdiction", "cn", "--tag", "cn", "--tag", "community-portable-smoke", "--index"
        ) $commands
        $importJson = $import.Output.Trim() | ConvertFrom-Json
        Assert-True ([int]$importJson.import.blocks_created -ge 4) "import created fewer than four authoritative blocks"
        Assert-True ($null -ne $importJson.index.generation_id) "import did not publish an index generation"
        $evidence.cli.import = [ordered]@{ blocks_created = [int]$importJson.import.blocks_created; index_generation = [string]$importJson.index.generation_id; index_status = [string]$importJson.index.status }

        $status = (Invoke-Captured "cli-index-status" $cli @("--workspace", $workspace, "index", "status") $commands).Output.Trim() | ConvertFrom-Json
        if ($RequireBge) {
            Assert-True ($status.embedding_fingerprint -cmatch '^BAAI/bge-small-zh-v1\.5@1\.0\.0-qdrant-46fbe35f:fastembed-[^:]+-ort-dynamic-cpu:[0-9a-f]+:512$') "ZIP did not use pinned BGE with CPU ORT"
        } else {
            Assert-True ($status.embedding_fingerprint -eq "local-hash-char-ngram-v1:256") "ZIP did not select expected hash fallback"
        }
        Assert-True ([int]$status.expected_items -eq 5) "index status reported unexpected item count"
        $evidence.cli.index_status = [ordered]@{ embedding_fingerprint = [string]$status.embedding_fingerprint; tokenizer_fingerprint = [string]$status.tokenizer_fingerprint; expected_items = [int]$status.expected_items; optional_bge_selected = [bool]$RequireBge }

        $search = (Invoke-Captured "cli-search" $cli @(
            "--workspace", $workspace, "search", $query, "--limit", "5", "--json", "--explain",
            "--authority", "effective", "--as-of", "2026-12-19", "--jurisdiction", "cn", "--source-id", "community-portable-smoke"
        ) $commands).Output.Trim() | ConvertFrom-Json
        Assert-True ($search.mode -eq "hybrid") "search did not report hybrid mode"
        Assert-True ($search.evidence_status -eq "sufficient") "search was not sufficient"
        Assert-True ([int]$search.hits.Count -ge 1) "search returned no hits"
        if ($RequireBge) {
            Assert-True (@($search.hits | Where-Object { $_.dense_rank -gt 0 -and $null -ne $_.dense_similarity }).Count -gt 0) "BGE search returned no dense matches"
        }
        $matchedRank = 0
        for ($index = 0; $index -lt $search.hits.Count; $index++) {
            if ([string]$search.hits[$index].excerpt.Contains($expectedPhrase)) { $matchedRank = $index + 1; break }
        }
        Assert-True ($matchedRank -gt 0) "no hit contained the expected labour-contract notice period"
        $topBlockId = [string]$search.hits[0].block_id
        $evidence.cli.search = [ordered]@{ mode = [string]$search.mode; evidence_status = [string]$search.evidence_status; hit_count = [int]$search.hits.Count; expected_phrase_rank = $matchedRank; top_block_id = $topBlockId; top_title = [string]$search.hits[0].title }

        $shown = (Invoke-Captured "cli-show-authority" $cli @("--workspace", $workspace, "show", $topBlockId, "--json") $commands).Output.Trim() | ConvertFrom-Json
        $shownText = [string]$shown.text
        Assert-True ($shownText.Contains($expectedPhrase)) "show did not return expected authoritative text"
        $evidence.cli.authority_show = [ordered]@{ block_id = [string]$shown.block_id; expected_phrase_present = $true; title = [string]$shown.title }

        [void](Invoke-Captured "cli-backup-create" $cli @("--workspace", $workspace, "backup", "create", $backupDirectory) $commands)
        Assert-True (Test-Path -LiteralPath $backupDirectory -PathType Container) "backup directory was not created"
        [void](Invoke-Captured "cli-backup-restore" $cli @("--workspace", $restoredWorkspace, "backup", "restore", $backupDirectory) $commands)
        [void](Invoke-Captured "cli-restored-index-rebuild" $cli @("--workspace", $restoredWorkspace, "index", "rebuild") $commands)
        $rebuilt = (Invoke-Captured "cli-restored-index-status" $cli @("--workspace", $restoredWorkspace, "index", "status") $commands).Output.Trim() | ConvertFrom-Json
        Assert-True ($rebuilt.embedding_fingerprint -ceq $status.embedding_fingerprint) "restored index changed embedding provider"
        $evidence.cli.restored_embedding_fingerprint = [string]$rebuilt.embedding_fingerprint
        $restored = (Invoke-Captured "cli-restored-search" $cli @("--workspace", $restoredWorkspace, "search", $query, "--limit", "5", "--json", "--authority", "effective", "--as-of", "2026-12-19", "--jurisdiction", "cn") $commands).Output.Trim() | ConvertFrom-Json
        Assert-True ($restored.mode -eq "hybrid") "restored search mode was not hybrid"
        Assert-True ($restored.evidence_status -eq "sufficient") "restored search was not sufficient"
        Assert-True ([int]$restored.hits.Count -ge 1) "restored search returned no hits"
        if ($RequireBge) {
            Assert-True (@($restored.hits | Where-Object { $_.dense_rank -gt 0 -and $null -ne $_.dense_similarity }).Count -gt 0) "restored BGE search returned no dense matches"
        }
        $evidence.cli.backup = [ordered]@{ created = $true; restored = $true; index_rebuilt = $true; restored_search_mode = [string]$restored.mode; restored_evidence_status = [string]$restored.evidence_status; restored_hit_count = [int]$restored.hits.Count }
    } finally { Pop-Location }

    Add-Type -Path $probeSource
    $subsystem = [LawKbPeInspector]::GetSubsystem($desktop)
    Assert-True ($subsystem -eq 2) "portable lawkb-desktop.exe is not IMAGE_SUBSYSTEM_WINDOWS_GUI (2)"
    $evidence.desktop.pe_subsystem = [ordered]@{ value = $subsystem; name = "IMAGE_SUBSYSTEM_WINDOWS_GUI" }
    foreach ($path in @($startupLog, $lockOverride)) { if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force } }
    $desktopProcess = Start-Process -FilePath $desktop -WorkingDirectory $profileDocuments -PassThru
    $opened = Wait-Until {
        if ($desktopProcess.HasExited) { return $true }
        return (Test-Path -LiteralPath $startupLog) -and ([IO.File]::ReadAllText($startupLog, [Text.Encoding]::UTF8) -match "GPUI window opened|GPUI window creation failed")
    } 45
    $startupText = if (Test-Path -LiteralPath $startupLog) { [IO.File]::ReadAllText($startupLog, [Text.Encoding]::UTF8) } else { "" }
    if ($opened -and -not $desktopProcess.HasExited -and $startupText -match "GPUI window opened") {
        $evidence.desktop.status = "window-opened"
        $evidence.desktop.first_instance_pid = $desktopProcess.Id
        $evidence.desktop.window_opened = $true
        $second = Start-Process -FilePath $desktop -WorkingDirectory $profileDocuments -PassThru
        Assert-True ($second.WaitForExit(15000)) "second portable desktop instance did not exit"
        Assert-True ($second.ExitCode -eq 0) "second portable desktop instance exited with $($second.ExitCode)"
        $desktopProcess.Refresh()
        Assert-True (-not $desktopProcess.HasExited) "first portable desktop exited after second launch"
        $activationObserved = Wait-Until { [IO.File]::ReadAllText($startupLog, [Text.Encoding]::UTF8) -match "existing desktop activation requested" } 10
        $evidence.desktop.single_instance = [ordered]@{ second_process_exit_code = $second.ExitCode; second_process_exited = $true; first_process_still_alive = $true; activation_requested = [bool]$activationObserved }
        $probe = New-Object LawKbWindowProbe($profileDocuments)
        $probe.Start()
        Start-Sleep -Milliseconds 300
        $observations = @($probe.Snapshot())
        $desktopWindows = @($observations | Where-Object {
            $_.ProcessId -eq $desktopProcess.Id -and $_.ClassName -notin @("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "PseudoConsoleWindow")
        } | ForEach-Object { [ordered]@{ class = $_.ClassName; title = $_.Title } })
        $consoleWindows = @($observations | Where-Object {
            $_.ClassName -in @("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "PseudoConsoleWindow")
        } | ForEach-Object { [ordered]@{ process = $_.ProcessName; class = $_.ClassName; title = $_.Title } })
        $evidence.desktop.window_probe = [ordered]@{ expected_desktop_windows = $desktopWindows; visible_console_windows = $consoleWindows }
        Assert-True ($consoleWindows.Count -eq 0) "portable desktop exposed a visible console window"
    } else {
        $reason = if ($desktopProcess.HasExited) { "desktop exited before opening a window with code $($desktopProcess.ExitCode)" } elseif ($startupText -match "GPUI window creation failed") { "GPUI reported window creation failure" } else { "window startup was not observable within 45 seconds" }
        if (-not $AllowUnavailableDesktop) { Fail $reason }
        $evidence.desktop.status = "window-unavailable-in-runner"
        $evidence.desktop.window_opened = $false
        $evidence.desktop.unavailable_reason = $reason
    }
    $evidence.result = "passed"
} catch {
    $failed = $_
    $evidence.result = "failed"
    $evidence.error = [string]$_.Exception.Message
} finally {
    if ($desktopProcess) {
        try {
            if (-not $desktopProcess.HasExited) {
                Stop-Process -Id $desktopProcess.Id -Force -ErrorAction SilentlyContinue
                [void]$desktopProcess.WaitForExit(5000)
            }
        } catch { }
    }
    Stop-PortableProcesses $workRoot
    foreach ($name in $originalEnv.Keys) { [Environment]::SetEnvironmentVariable($name, $originalEnv[$name], "Process") }
    $evidence.finished_utc = [DateTime]::UtcNow.ToString("o")
    Write-Utf8NoBom $evidenceFullPath (($evidence | ConvertTo-Json -Depth 12) + "`n")
    if (-not $KeepWorkDir -and (Test-Path -LiteralPath $workRoot)) {
        $resolvedWork = [IO.Path]::GetFullPath($workRoot).TrimEnd("\")
        $tempPrefix = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd("\") + "\"
        if (-not $resolvedWork.StartsWith($tempPrefix, [StringComparison]::OrdinalIgnoreCase) -or
            -not (Split-Path -Leaf $resolvedWork).StartsWith("lawkb-port-", [StringComparison]::OrdinalIgnoreCase)) {
            Fail "refusing to remove unexpected work directory: $resolvedWork"
        }
        Remove-Item -LiteralPath $resolvedWork -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if ($failed) { throw $failed }
Write-Output "windows portable community smoke passed: $EvidencePath"
