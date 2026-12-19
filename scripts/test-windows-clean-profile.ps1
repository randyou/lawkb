param(
    [string]$InstallerPath = "",
    [string]$EvidencePath = "",
    [switch]$KeepWorkDir
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$windowsRoot = $env:SystemRoot
$powerShell = Join-Path $windowsRoot "System32\WindowsPowerShell\v1.0\powershell.exe"
$regExe = Join-Path $windowsRoot "System32\reg.exe"
$probeSource = Join-Path $PSScriptRoot "windows-clean-profile-probe.cs"
$fixtureSource = Join-Path $repo "tests\fixtures\windows-clean-profile\labour-contract-law.md"
$querySource = Join-Path $repo "tests\fixtures\windows-clean-profile\query.txt"
$expectedPhraseSource = Join-Path $repo "tests\fixtures\windows-clean-profile\expected-phrase.txt"
$uninstallKey = "HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\LawKB"
$uninstallPowerShellPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LawKB"
$installerDisplayName = "lawkb-v0.1.0-acceptance.1-windows-x64-setup.exe"

function Write-Utf8NoBom([string]$Path, [string]$Text) {
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    [IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Fail([string]$Message) {
    throw "Windows clean-profile smoke failed: $Message"
}

function Assert-True([bool]$Condition, [string]$Message) {
    if (-not $Condition) {
        Fail $Message
    }
}

function Get-RegistryValue([string]$Path, [string]$Name) {
    return (Get-ItemProperty -LiteralPath $Path -Name $Name -ErrorAction Stop).$Name
}

function Get-ShortcutTarget([string]$Path) {
    $shell = New-Object -ComObject WScript.Shell
    return $shell.CreateShortcut($Path).TargetPath
}

function Find-LawKbShortcuts(
    [string]$ProfileRoot,
    [string]$RealDesktopShortcut,
    [string]$RealStartMenuShortcut
) {
    $found = @()
    if (Test-Path -LiteralPath $ProfileRoot) {
        $found += @(Get-ChildItem -LiteralPath $ProfileRoot -Recurse -Force -Filter "LawKB.lnk" -File -ErrorAction SilentlyContinue)
    }
    foreach ($candidate in @($RealDesktopShortcut, $RealStartMenuShortcut)) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            $found += Get-Item -LiteralPath $candidate
        }
    }
    return @($found | Sort-Object FullName -Unique)
}

function Remove-SafeWorkRoot([string]$Path, [string]$AllowedParent) {
    if (-not (Test-Path -LiteralPath $Path)) {
        return
    }
    $resolvedPath = [IO.Path]::GetFullPath($Path).TrimEnd("\")
    $resolvedParent = [IO.Path]::GetFullPath($AllowedParent).TrimEnd("\") + "\"
    $leaf = Split-Path -Leaf $resolvedPath
    if (-not $resolvedPath.StartsWith($resolvedParent, [StringComparison]::OrdinalIgnoreCase) -or
        -not $leaf.StartsWith("lawkb-clean-profile-", [StringComparison]::OrdinalIgnoreCase)) {
        Fail "refusing to recursively remove unexpected path $resolvedPath"
    }
    Remove-Item -LiteralPath $resolvedPath -Recurse -Force -ErrorAction SilentlyContinue
    Assert-True (-not (Test-Path -LiteralPath $resolvedPath)) "temporary work directory was not cleaned: $resolvedPath"
}

function Invoke-Captured(
    [string]$Name,
    [string]$FilePath,
    [string[]]$Arguments,
    [string]$LogDirectory,
    [System.Collections.ArrayList]$Commands
) {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $output = & $FilePath @Arguments 2>&1 | Out-String
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }
    $logPath = Join-Path $LogDirectory ($Name + ".log")
    Write-Utf8NoBom $logPath $output
    $safeArguments = @($Arguments | ForEach-Object {
        ([string]$_).Replace($workRoot, "<work-root>")
    })
    [void]$Commands.Add([ordered]@{
        name = $Name
        executable = [IO.Path]::GetFileName($FilePath)
        arguments = $safeArguments
        exit_code = $code
        output_file = [IO.Path]::GetFileName($logPath)
        output_sha256 = Get-Sha256 $logPath
    })
    if ($code -ne 0) {
        Fail "$Name exited with code $code`n$output"
    }
    return [pscustomobject]@{
        Code = $code
        Output = $output
        LogPath = $logPath
    }
}

function Wait-Until([scriptblock]$Condition, [int]$TimeoutSeconds, [string]$Description) {
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) {
            return
        }
        Start-Sleep -Milliseconds 100
    }
    Fail "timed out waiting for $Description"
}

function Get-LawKbProcessesUnderRoot([string]$Root) {
    $fullRoot = [IO.Path]::GetFullPath($Root).TrimEnd("\") + "\"
    $matches = @()
    foreach ($name in @("lawkb-desktop.exe", "lawkb-cli.exe", "lawkb-worker.exe")) {
        foreach ($process in @(Get-Process -Name ($name -replace "\.exe$", "") -ErrorAction SilentlyContinue)) {
            try {
                $path = $process.Path
                if ($path -and [IO.Path]::GetFullPath($path).StartsWith(
                    $fullRoot,
                    [StringComparison]::OrdinalIgnoreCase
                )) {
                    $matches += $process
                }
            } catch {
                # The process may have exited while its path was queried.
            }
        }
    }
    return $matches
}

function Stop-LawKbProcessesUnderRoot([string]$Root) {
    foreach ($process in @(Get-LawKbProcessesUnderRoot $Root)) {
        try {
            if (-not $process.HasExited) {
                Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
                $process.WaitForExit(5000) | Out-Null
            }
        } catch {
            # Best-effort cleanup; the installer/uninstaller assertions still
            # fail if a process left application files behind.
        }
    }
}

function Remove-InstallerProfileArtifactsIfOwned(
    [string]$InstallRoot,
    [string]$DesktopShortcut,
    [string]$StartMenuDirectory
) {
    if (Test-Path -LiteralPath $uninstallPowerShellPath) {
        try {
            $location = Get-RegistryValue $uninstallPowerShellPath "InstallLocation"
            if ($location -and
                [IO.Path]::GetFullPath($location).TrimEnd("\").Equals(
                    [IO.Path]::GetFullPath($InstallRoot).TrimEnd("\"),
                    [StringComparison]::OrdinalIgnoreCase
                )) {
                Remove-Item -LiteralPath $uninstallPowerShellPath -Recurse -Force
            }
        } catch {
            # The exact test key may already have been removed by NSIS.
        }
    }
    foreach ($shortcut in @(
        $DesktopShortcut,
        (Join-Path $StartMenuDirectory "LawKB.lnk")
    )) {
        if (Test-Path -LiteralPath $shortcut) {
            try {
                $target = Get-ShortcutTarget $shortcut
                if ($target -and [IO.Path]::GetFullPath($target).StartsWith(
                    [IO.Path]::GetFullPath($InstallRoot).TrimEnd("\") + "\",
                    [StringComparison]::OrdinalIgnoreCase
                )) {
                    Remove-Item -LiteralPath $shortcut -Force
                }
            } catch {
                # A malformed/partially removed test shortcut is safe to leave
                # for explicit inspection rather than deleting by broad name.
            }
        }
    }
    if (Test-Path -LiteralPath $StartMenuDirectory) {
        $remaining = @(Get-ChildItem -LiteralPath $StartMenuDirectory -Force -ErrorAction SilentlyContinue)
        if ($remaining.Count -eq 0) {
            Remove-Item -LiteralPath $StartMenuDirectory -Force
        }
    }
}

Assert-True ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) "this smoke only runs on Windows"
Assert-True (Test-Path -LiteralPath $probeSource -PathType Leaf) "window probe source is missing"
Assert-True (Test-Path -LiteralPath $fixtureSource -PathType Leaf) "clean-profile fixture is missing"
Assert-True (Test-Path -LiteralPath $querySource -PathType Leaf) "clean-profile query is missing"
Assert-True (Test-Path -LiteralPath $expectedPhraseSource -PathType Leaf) "clean-profile expected phrase is missing"
if (-not $InstallerPath) {
    $candidate = Join-Path $repo "dist\windows-installer\$installerDisplayName"
    if (Test-Path -LiteralPath $candidate) {
        $InstallerPath = $candidate
    } elseif ($env:LAWKB_WINDOWS_INSTALLER) {
        $InstallerPath = $env:LAWKB_WINDOWS_INSTALLER
    } else {
        Fail "pass -InstallerPath or set LAWKB_WINDOWS_INSTALLER"
    }
}
Assert-True (Test-Path -LiteralPath $InstallerPath -PathType Leaf) "installer not found: $InstallerPath"
$installer = (Resolve-Path -LiteralPath $InstallerPath).Path
$installerHash = Get-Sha256 $installer
Assert-True ([IO.Path]::GetExtension($installer).Equals(".exe", [StringComparison]::OrdinalIgnoreCase)) "installer must be an .exe"

$systemTemp = [IO.Path]::GetTempPath()
$workRoot = Join-Path $systemTemp ("lawkb-clean-profile-" + [Guid]::NewGuid().ToString("N"))
$profileRoot = Join-Path $workRoot "profile"
$profileHome = Join-Path $profileRoot "home"
$profileLocal = Join-Path $profileRoot "local"
$profileRoaming = Join-Path $profileRoot "roaming"
$profileTemp = Join-Path $profileRoot "temp"
$profileDocuments = Join-Path $profileHome "Documents"
$profileConfig = Join-Path $profileRoaming "LawKB"
$installRoot = Join-Path $workRoot "install"
$evidenceDir = Join-Path $workRoot "evidence"
$logDir = Join-Path $evidenceDir "logs"
$startupLog = Join-Path $evidenceDir "desktop-startup.log"
$lockOverride = Join-Path $evidenceDir "desktop-instance.lock"

if (-not $EvidencePath) {
    $EvidencePath = Join-Path $repo "reports\acceptance\windows-clean-profile-evidence.json"
}
$evidenceFullPath = [IO.Path]::GetFullPath($EvidencePath)

$desktopFolder = [Environment]::GetFolderPath("Desktop")
$programsFolder = [Environment]::GetFolderPath("Programs")
$desktopShortcut = Join-Path $desktopFolder "LawKB.lnk"
$startMenuDirectory = Join-Path $programsFolder "LawKB"
$startMenuShortcut = Join-Path $startMenuDirectory "LawKB.lnk"
$defaultInstallRoot = Join-Path $env:LOCALAPPDATA "Programs\LawKB"

Assert-True (-not (Test-Path -LiteralPath $uninstallPowerShellPath)) "refusing to run because HKCU LawKB uninstall metadata already exists"
Assert-True (-not (Test-Path -LiteralPath $startMenuDirectory)) "refusing to run because the Start Menu LawKB directory already exists"
Assert-True (-not (Test-Path -LiteralPath $desktopShortcut)) "refusing to run because a Desktop LawKB shortcut already exists"
Assert-True (-not (Test-Path -LiteralPath $defaultInstallRoot)) "refusing to run because the default per-user LawKB install already exists"

$candidateMetadata = $installer + ".manifest.json"
$expectedInstaller = $null
if (Test-Path -LiteralPath $candidateMetadata) {
    $expectedInstaller = [IO.File]::ReadAllText($candidateMetadata, [Text.Encoding]::UTF8) | ConvertFrom-Json
    if ($expectedInstaller.installer.sha256) {
        Assert-True ($installerHash -eq [string]$expectedInstaller.installer.sha256) "installer SHA-256 does not match its sidecar manifest"
    }
}

$installerSignature = Get-AuthenticodeSignature -LiteralPath $installer
$signerSubject = $null
$signerThumbprint = $null
if ($installerSignature.SignerCertificate) {
    $signerSubject = $installerSignature.SignerCertificate.Subject
    $signerThumbprint = $installerSignature.SignerCertificate.Thumbprint
}

foreach ($directory in @(
    $profileHome,
    $profileLocal,
    $profileRoaming,
    $profileTemp,
    $profileDocuments,
    $profileConfig,
    $installRoot,
    $logDir
)) {
    New-Item -ItemType Directory -Force -Path $directory | Out-Null
}

$originalEnv = @{}
$variablesToSet = @(
    "USERPROFILE",
    "HOME",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
    "PATH",
    "LAWKB_CONFIG_DIR",
    "LAWKB_DESKTOP_STARTUP_LOG",
    "LAWKB_DESKTOP_INSTANCE_LOCK"
)
$variablesToRemove = @(
    "LAWKB_WORKER_BIN",
    "LAWKB_EMBEDDING_PACK",
    "LAWKB_EVIDENCE_POLICY",
    "ORT_DYLIB_PATH",
    "GPUI_FXC_PATH",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "RUSTUP_TOOLCHAIN",
    "PYTHONHOME",
    "PYTHONPATH",
    "VIRTUAL_ENV"
)
foreach ($name in @($variablesToSet + $variablesToRemove)) {
    $originalEnv[$name] = [Environment]::GetEnvironmentVariable($name, "Process")
}

$probe = $null
$firstDesktop = $null
$secondDesktop = $null
$uninstalled = $false
$evidence = [ordered]@{
    schema_version = 1
    scope = "clean-profile-not-clean-vm"
    date_utc = [DateTime]::UtcNow.ToString("o")
    result = "running"
    installer = [ordered]@{
        name = [IO.Path]::GetFileName($installer)
        size_bytes = (Get-Item -LiteralPath $installer).Length
        sha256 = $installerHash
        signature_status = [string]$installerSignature.Status
        signer_subject = $signerSubject
        signer_thumbprint = $signerThumbprint
    }
    isolation = [ordered]@{
        work_root_leaf = [IO.Path]::GetFileName($workRoot)
        install_location = "temporary work root/install"
        child_userprofile = "temporary work root/profile/home"
        child_appdata = "temporary work root/profile/roaming"
        child_localappdata = "temporary work root/profile/local"
        child_temp = "temporary work root/profile/temp"
        child_path = "$windowsRoot\System32;$windowsRoot"
        development_tools_visible_in_child_path = @()
        profile_artifacts_existed_before = $false
        note = "The installer's HKCU uninstall metadata targets the signed-in user's registry hive; preflight refuses existing LawKB state and cleanup verifies only this temporary install's key is removed. Shortcut paths can follow either the isolated profile environment or Windows shell-folder resolution and are checked in both."
    }
    install = [ordered]@{}
    cli = [ordered]@{ commands = (New-Object System.Collections.ArrayList) }
    desktop = [ordered]@{}
    visible_window_check = [ordered]@{}
    uninstall = [ordered]@{}
    cleanup = [ordered]@{}
    limits = @(
        "This is a clean-profile and clean-install-directory smoke on the build host, not a clean Windows VM.",
        "No Windows Sandbox/Hyper-V isolation was available to this non-elevated run.",
        "The self-signed installer is local acceptance material and is not publicly trusted or timestamped.",
        "The prebuilt installed GPUI window was startup/single-instance smoked; full interactive import/search UI was covered by the separate driver acceptance report."
    )
}

try {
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
    foreach ($name in $variablesToRemove) {
        [Environment]::SetEnvironmentVariable($name, $null, "Process")
    }

    $visibleTools = @()
    foreach ($tool in @("cargo.exe", "rustc.exe", "fxc.exe", "python.exe", "python3.exe", "git.exe")) {
        $command = Get-Command $tool -ErrorAction SilentlyContinue |
            Where-Object { $_.CommandType -eq "Application" } |
            Select-Object -First 1
        if ($command) {
            $visibleTools += $command.Source
        }
    }
    $evidence.isolation.development_tools_visible_in_child_path = @($visibleTools)
    Assert-True ($visibleTools.Count -eq 0) ("development tools remain visible to child processes: " + ($visibleTools -join ", "))
    Assert-True ($env:PATH -notmatch "cargo|rust|target|workspace-python|\.cargo") "child PATH still contains a development location"

    $sentinel = Join-Path $installRoot "workspace-sentinel.txt"
    Write-Utf8NoBom $sentinel "preserve-user-data`n"

    $installProcess = Start-Process -FilePath $installer `
        -ArgumentList "/S /D=$installRoot" `
        -WorkingDirectory $profileHome `
        -PassThru -Wait
    $evidence.install.exit_code = $installProcess.ExitCode
    Assert-True ($installProcess.ExitCode -eq 0) "silent installer exited with $($installProcess.ExitCode)"

    $installedApp = Join-Path $installRoot "app"
    $binDirectory = Join-Path $installedApp "bin"
    $cli = Join-Path $binDirectory "lawkb-cli.exe"
    $worker = Join-Path $binDirectory "lawkb-worker.exe"
    $desktop = Join-Path $binDirectory "lawkb-desktop.exe"
    $uninstaller = Join-Path $installRoot "uninstall.exe"
    $verifier = Join-Path $installedApp "verify-package.ps1"
    foreach ($required in @($installedApp, $cli, $worker, $desktop, $uninstaller, $verifier)) {
        Assert-True (Test-Path -LiteralPath $required) "installer did not create $required"
    }
    Assert-True (-not (Test-Path -LiteralPath $defaultInstallRoot)) "/D install unexpectedly wrote the default install directory"

    $verifyResult = Invoke-Captured "installed-package-verify" $powerShell @(
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        $verifier,
        "-PackageDir",
        $installedApp
    ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands)
    $evidence.install.payload_verified = $true

    Assert-True (Test-Path -LiteralPath $uninstallPowerShellPath) "installer did not write HKCU uninstall metadata"
    $installedVersion = Get-RegistryValue $uninstallPowerShellPath "DisplayVersion"
    $registeredLocation = Get-RegistryValue $uninstallPowerShellPath "InstallLocation"
    Assert-True ($registeredLocation -eq $installRoot) "uninstall metadata points to an unexpected install location"
    $shortcuts = @(Find-LawKbShortcuts $profileRoot $desktopShortcut $startMenuShortcut)
    Assert-True ($shortcuts.Count -eq 2) "installer did not create exactly two LawKB shortcuts (found $($shortcuts.Count))"
    foreach ($shortcut in $shortcuts) {
        $shortcutTarget = Get-ShortcutTarget $shortcut.FullName
        Assert-True ($shortcutTarget.Equals($desktop, [StringComparison]::OrdinalIgnoreCase)) "LawKB shortcut target is wrong: $($shortcut.FullName)"
    }
    $evidence.install.display_version = $installedVersion
    $evidence.install.shortcuts_created = $shortcuts.Count
    $evidence.install.shortcut_locations = @($shortcuts | ForEach-Object {
        if ($_.FullName.StartsWith(
            [IO.Path]::GetFullPath($profileRoot).TrimEnd("\") + "\",
            [StringComparison]::OrdinalIgnoreCase
        )) {
            "<isolated-profile>" + $_.FullName.Substring(
                [IO.Path]::GetFullPath($profileRoot).TrimEnd("\").Length
            )
        } else {
            "<signed-in-user-shell>/" + $_.PSChildName
        }
    })
    $evidence.install.payload_tree_sha256 = Get-RegistryValue $uninstallPowerShellPath "PayloadTreeSha256"

    Add-Type -Path $probeSource
    $subsystem = [LawKbPeInspector]::GetSubsystem($desktop)
    Assert-True ($subsystem -eq 2) "installed lawkb-desktop.exe is not IMAGE_SUBSYSTEM_WINDOWS_GUI (2)"
    $evidence.desktop.pe_subsystem = [ordered]@{
        value = $subsystem
        name = "IMAGE_SUBSYSTEM_WINDOWS_GUI"
    }

    $probe = New-Object LawKbWindowProbe($installRoot)
    $probe.Start()

    $workspace = Join-Path $profileDocuments "workspace"
    $restoredWorkspace = Join-Path $profileDocuments "restored-workspace"
    $backupDirectory = Join-Path $profileDocuments "authority-backup"
    $fixture = Join-Path $profileDocuments "labour-contract-law.md"
    $fixtureText = [IO.File]::ReadAllText($fixtureSource, [Text.Encoding]::UTF8)
    $query = ([IO.File]::ReadAllText($querySource, [Text.Encoding]::UTF8)).Trim()
    $expectedPhrase = ([IO.File]::ReadAllText($expectedPhraseSource, [Text.Encoding]::UTF8)).Trim()
    Assert-True (-not [string]::IsNullOrWhiteSpace($query)) "clean-profile query is empty"
    Assert-True (-not [string]::IsNullOrWhiteSpace($expectedPhrase)) "clean-profile expected phrase is empty"
    Write-Utf8NoBom $fixture $fixtureText
    Push-Location $profileDocuments
    try {
        [void](Invoke-Captured "cli-init" $cli @(
            "--workspace", $workspace, "init"
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands))

        $importResult = Invoke-Captured "cli-import-index" $cli @(
            "--workspace", $workspace,
            "import", $fixture,
            "--title", "Labour Contract Law (offline acceptance excerpt)",
            "--kind", "regulation",
            "--source-id", "clean-profile-smoke",
            "--external-version-id", "2026-12-19",
            "--status", "effective",
            "--effective-from", "2020-01-01",
            "--effective-to", "2099-12-31",
            "--jurisdiction", "cn",
            "--tag", "cn",
            "--tag", "clean-profile",
            "--index"
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands)
        $importJson = $importResult.Output.Trim() | ConvertFrom-Json
        Assert-True ([int]$importJson.import.blocks_created -ge 4) "import created fewer than four authoritative blocks"
        Assert-True ($null -ne $importJson.index.generation_id) "import did not publish an index generation"
        $evidence.cli.import = [ordered]@{
            blocks_created = [int]$importJson.import.blocks_created
            index_generation = [string]$importJson.index.generation_id
            duplicate = [bool]$importJson.import.duplicate
            index_status = [string]$importJson.index.status
        }

        $statusResult = Invoke-Captured "cli-index-status" $cli @(
            "--workspace", $workspace, "index", "status"
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands)
        $statusJson = $statusResult.Output.Trim() | ConvertFrom-Json
        $statusText = $statusJson | ConvertTo-Json -Depth 8 -Compress
        Assert-True ($statusText -match "fastembed|bge|512") "packaged index did not report the BGE embedding dimensions/fingerprint"
        $evidence.cli.index_status = [ordered]@{
            raw_excerpt = $statusText.Substring(0, [Math]::Min(1000, $statusText.Length))
        }

        $searchResult = Invoke-Captured "cli-search" $cli @(
            "--workspace", $workspace,
            "search", $query,
            "--limit", "5",
            "--json",
            "--explain",
            "--authority", "effective",
            "--as-of", "2026-12-19",
            "--jurisdiction", "cn",
            "--source-id", "clean-profile-smoke"
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands)
        $searchJson = $searchResult.Output.Trim() | ConvertFrom-Json
        Assert-True ($searchJson.mode -eq "hybrid") "CLI search mode was not hybrid"
        Assert-True ($searchJson.evidence_status -eq "sufficient") "CLI search evidence was not sufficient"
        Assert-True ([int]$searchJson.hits.Count -ge 1) "CLI search returned no hits"
        $matchedRank = 0
        for ($index = 0; $index -lt $searchJson.hits.Count; $index++) {
            $hitExcerpt = [string]$searchJson.hits[$index].excerpt
            if ($hitExcerpt.Contains($expectedPhrase)) {
                $matchedRank = $index + 1
                break
            }
        }
        Assert-True ($matchedRank -gt 0) "no returned hit contained the labor-contract notice period"
        $evidence.cli.search = [ordered]@{
            mode = [string]$searchJson.mode
            evidence_status = [string]$searchJson.evidence_status
            hit_count = [int]$searchJson.hits.Count
            expected_phrase_rank = $matchedRank
            top_block_id = [string]$searchJson.hits[0].block_id
            top_title = [string]$searchJson.hits[0].title
            titles = @($searchJson.hits | ForEach-Object { [string]$_.title })
        }

        $backupResult = Invoke-Captured "cli-backup-create" $cli @(
            "--workspace", $workspace, "backup", "create", $backupDirectory
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands)
        Assert-True (Test-Path -LiteralPath $backupDirectory) "backup directory was not created"

        [void](Invoke-Captured "cli-backup-restore" $cli @(
            "--workspace", $restoredWorkspace, "backup", "restore", $backupDirectory
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands))
        [void](Invoke-Captured "cli-restored-index-rebuild" $cli @(
            "--workspace", $restoredWorkspace, "index", "rebuild"
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands))
        $restoredSearch = Invoke-Captured "cli-restored-search" $cli @(
            "--workspace", $restoredWorkspace,
            "search", $query,
            "--limit", "5",
            "--json",
            "--authority", "effective",
            "--as-of", "2026-12-19",
            "--jurisdiction", "cn"
        ) $logDir ([System.Collections.ArrayList]$evidence.cli.commands)
        $restoredJson = $restoredSearch.Output.Trim() | ConvertFrom-Json
        Assert-True ($restoredJson.mode -eq "hybrid") "restored CLI search mode was not hybrid"
        Assert-True ($restoredJson.evidence_status -eq "sufficient") "restored CLI search evidence was not sufficient"
        Assert-True ([int]$restoredJson.hits.Count -ge 1) "restored CLI search returned no hits"
        $evidence.cli.backup = [ordered]@{
            created = $true
            restored = $true
            index_rebuilt = $true
            restored_search_mode = [string]$restoredJson.mode
            restored_evidence_status = [string]$restoredJson.evidence_status
            restored_hit_count = [int]$restoredJson.hits.Count
        }

        $cliWindowObservations = @($probe.Snapshot())
        $evidence.visible_window_check.cli_and_worker = [ordered]@{
            observation_ms = 20
            visible_windows = @($cliWindowObservations | ForEach-Object {
                [ordered]@{
                    process = $_.ProcessName
                    class = $_.ClassName
                    title = $_.Title
                }
            })
        }
        Assert-True ($cliWindowObservations.Count -eq 0) "CLI/worker created a visible top-level window (possible black console)"

        $firstDesktop = Start-Process -FilePath $desktop `
            -WorkingDirectory $profileDocuments `
            -PassThru
        Wait-Until {
            if (Test-Path -LiteralPath $startupLog) {
                $text = [IO.File]::ReadAllText($startupLog, [Text.Encoding]::UTF8)
                return $text -match "GPUI window opened"
            }
            return $false
        } 30 "installed desktop GPUI window"
        Assert-True (-not $firstDesktop.HasExited) "installed desktop exited before the window opened"
        Wait-Until {
            $firstDesktop.Refresh()
            return $firstDesktop.MainWindowHandle -ne [IntPtr]::Zero
        } 15 "installed desktop MainWindowHandle"
        $startupText = [IO.File]::ReadAllText($startupLog, [Text.Encoding]::UTF8)
        Assert-True ($startupText -match "GPUI event loop entered") "startup log is missing event-loop entry"
        Assert-True ($startupText -match "GPUI initialization completed") "startup log is missing initialization completion"
        $evidence.desktop.first_instance = [ordered]@{
            pid = $firstDesktop.Id
            alive_after_window = $true
            main_window_handle_nonzero = ($firstDesktop.MainWindowHandle -ne [IntPtr]::Zero)
            startup_log_has_gpui_window = $true
        }

        $secondDesktop = Start-Process -FilePath $desktop `
            -WorkingDirectory $profileDocuments `
            -PassThru
        Assert-True ($secondDesktop.WaitForExit(15000)) "second desktop instance did not exit"
        Assert-True ($secondDesktop.ExitCode -eq 0) "second desktop instance exited with $($secondDesktop.ExitCode)"
        $firstDesktop.Refresh()
        Assert-True (-not $firstDesktop.HasExited) "first desktop instance exited when the second instance launched"
        Wait-Until {
            $text = [IO.File]::ReadAllText($startupLog, [Text.Encoding]::UTF8)
            return $text -match "existing desktop activation requested"
        } 10 "single-instance activation log"
        $secondStartupText = [IO.File]::ReadAllText($startupLog, [Text.Encoding]::UTF8)
        Assert-True ($secondStartupText -match "another LawKB desktop instance is already running") "second instance did not observe the owner PID"
        $evidence.desktop.second_instance = [ordered]@{
            pid = $secondDesktop.Id
            exit_code = $secondDesktop.ExitCode
            exited_without_opening_second_window = $true
            first_instance_still_alive = $true
            activation_requested = $true
        }

        Start-Sleep -Milliseconds 250
        $desktopObservations = @($probe.Snapshot() | Where-Object {
            $_.ProcessId -eq $firstDesktop.Id -or
            $_.ProcessName -in @("lawkb-cli.exe", "lawkb-worker.exe", "conhost.exe", "openconsole.exe", "windowsterminal.exe")
        })
        $consoleObservations = @($desktopObservations | Where-Object {
            $_.ClassName -in @("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "PseudoConsoleWindow")
        })
        $unexpectedProcessObservations = @($desktopObservations | Where-Object {
            $_.ProcessName -in @("lawkb-cli.exe", "lawkb-worker.exe")
        })
        $evidence.visible_window_check.desktop = [ordered]@{
            expected_desktop_windows = @($desktopObservations | Where-Object {
                $_.ProcessId -eq $firstDesktop.Id -and
                $_.ClassName -notin @("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "PseudoConsoleWindow")
            } | ForEach-Object {
                [ordered]@{ class = $_.ClassName; title = $_.Title }
            })
            visible_console_windows = @($consoleObservations | ForEach-Object {
                [ordered]@{ process = $_.ProcessName; class = $_.ClassName; title = $_.Title }
            })
        }
        Assert-True ($consoleObservations.Count -eq 0) "a LawKB child process exposed a visible console window"
        Assert-True ($unexpectedProcessObservations.Count -eq 0) "CLI/worker unexpectedly exposed a visible desktop window"

        try {
            [void]$firstDesktop.CloseMainWindow()
        } catch {
            # Fall through to Stop-Process below.
        }
        if (-not $firstDesktop.WaitForExit(10000)) {
            Stop-Process -Id $firstDesktop.Id -Force -ErrorAction SilentlyContinue
            [void]$firstDesktop.WaitForExit(5000)
        }
    } finally {
        Pop-Location
    }

    $outsideSentinel = Join-Path $installRoot "workspace-sentinel.txt"
    Assert-True (Test-Path -LiteralPath $outsideSentinel) "sentinel outside app disappeared before uninstall"

    $uninstallProcess = Start-Process -FilePath $uninstaller -ArgumentList "/S" -PassThru
    $uninstallFinished = $uninstallProcess.WaitForExit(30000)
    if ($uninstallFinished) {
        Assert-True ($uninstallProcess.ExitCode -eq 0) "silent uninstaller exited with $($uninstallProcess.ExitCode)"
    }
    Wait-Until { return -not (Test-Path -LiteralPath $installedApp) } 30 "NSIS to remove the installed app directory"
    $uninstalled = $true
    Assert-True (Test-Path -LiteralPath $sentinel) "uninstaller removed the workspace sentinel outside app"
    Assert-True (Test-Path -LiteralPath $workspace) "uninstaller removed the isolated user workspace"
    Assert-True (-not (Test-Path -LiteralPath $uninstallPowerShellPath)) "uninstaller left the HKCU uninstall metadata"
    $remainingShortcuts = @(Find-LawKbShortcuts $profileRoot $desktopShortcut $startMenuShortcut)
    Assert-True ($remainingShortcuts.Count -eq 0) "uninstaller left $($remainingShortcuts.Count) LawKB shortcut(s)"
    Assert-True (-not (Test-Path -LiteralPath $defaultInstallRoot)) "uninstaller/installer touched the default install directory"
    $evidence.uninstall = [ordered]@{
        exit_code = if ($uninstallFinished) { $uninstallProcess.ExitCode } else { $null }
        app_directory_removed = $true
        sentinel_outside_app_preserved = $true
        workspace_preserved = $true
        uninstall_registry_removed = $true
        shortcuts_removed = $true
        default_install_directory_untouched = $true
    }
    $evidence.result = "passed"
} catch {
    $evidence.result = "failed"
    $evidence["error"] = $_.Exception.Message
    if ($probe) {
        $evidence.visible_window_check["failure_snapshot"] = @($probe.Snapshot() | ForEach-Object {
            [ordered]@{
                process = $_.ProcessName
                class = $_.ClassName
                title = $_.Title
            }
        })
    }
    throw
} finally {
    if ($probe) {
        $probe.Dispose()
    }
    foreach ($process in @($firstDesktop, $secondDesktop)) {
        if ($process) {
            try {
                if (-not $process.HasExited) {
                    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
                    [void]$process.WaitForExit(5000)
                }
            } catch {
                # Best effort; path-scoped cleanup follows.
            }
        }
    }
    Stop-LawKbProcessesUnderRoot $installRoot
    $uninstallerPath = Join-Path $installRoot "uninstall.exe"
    $installedAppPath = Join-Path $installRoot "app"
    if (-not $uninstalled -and (Test-Path -LiteralPath $uninstallerPath)) {
        try {
            $cleanupUninstall = Start-Process -FilePath $uninstallerPath -ArgumentList "/S" -PassThru
            [void]$cleanupUninstall.WaitForExit(30000)
        } catch {
            # The bounded work-root cleanup below is the last fallback.
        }
    }
    Stop-LawKbProcessesUnderRoot $installRoot
    Remove-InstallerProfileArtifactsIfOwned $installRoot $desktopShortcut $startMenuDirectory
    foreach ($name in @($variablesToSet + $variablesToRemove)) {
        [Environment]::SetEnvironmentVariable($name, $originalEnv[$name], "Process")
    }
    foreach ($processPath in @($installedAppPath, $uninstallerPath)) {
        if (Test-Path -LiteralPath $processPath) {
            try {
                if ([IO.Path]::GetFullPath($processPath).StartsWith(
                    [IO.Path]::GetFullPath($installRoot).TrimEnd("\") + "\",
                    [StringComparison]::OrdinalIgnoreCase
                )) {
                    Remove-Item -LiteralPath $processPath -Recurse -Force -ErrorAction SilentlyContinue
                }
            } catch {
                # Work-root cleanup below will still run after processes are gone.
            }
        }
    }
    Remove-InstallerProfileArtifactsIfOwned $installRoot $desktopShortcut $startMenuDirectory
    if ($KeepWorkDir) {
        $evidence.cleanup = [ordered]@{
            work_directory_kept = $true
            work_directory = $workRoot
        }
    } else {
        try {
            Remove-SafeWorkRoot $workRoot $systemTemp
            $evidence.cleanup = [ordered]@{
                work_directory_kept = $false
                work_directory_removed = $true
            }
        } catch {
            $evidence.cleanup = [ordered]@{
                work_directory_kept = $false
                work_directory_removed = $false
                cleanup_error = $_.Exception.Message
            }
        }
    }
    $evidence.date_completed_utc = [DateTime]::UtcNow.ToString("o")
    Write-Utf8NoBom $evidenceFullPath ($evidence | ConvertTo-Json -Depth 14)
    Write-Output ("Windows clean-profile smoke: " + $evidence.result)
    Write-Output ("Evidence: " + $evidenceFullPath)
    if ($evidence.result -ne "passed") {
        Write-Error $evidence.error
    }
}
