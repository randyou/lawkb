param([Parameter(Mandatory)][int]$DesktopProcessId,
      [string]$MultiEvidenceQuery = '',
      [string]$ReaderExpectationsPath = '')
$ErrorActionPreference = 'Stop'
$app = Get-Process -Id $DesktopProcessId -ErrorAction Stop
if ($app.ProcessName -ne 'lawkb-desktop') { throw 'Expected the desktop test process' }
# Run only against a debug desktop built with --features driver.
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$element = [System.Windows.Automation.AutomationElement]
$scope = [System.Windows.Automation.TreeScope]
$control = [System.Windows.Automation.ControlType]
$invoke = [System.Windows.Automation.InvokePattern]::Pattern

# Process.MainWindowHandle is cached against the input desktop on some Windows hosts.
# Ask only the target process's UI threads; this also works on a non-interactive QA desktop.
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class LawKbTestWindow {
    private delegate bool Visit(IntPtr window, IntPtr arg);
    [StructLayout(LayoutKind.Sequential)] private struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] private static extern bool EnumThreadWindows(uint thread, Visit visit, IntPtr arg);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    public static IntPtr Find(Process process) {
        process.Refresh();
        long best = 0;
        IntPtr result = IntPtr.Zero;
        Visit visitor = delegate(IntPtr hwnd, IntPtr unused) {
            uint owner;
            Rect r;
            GetWindowThreadProcessId(hwnd, out owner);
            if (owner == (uint)process.Id && IsWindowVisible(hwnd) && GetClientRect(hwnd, out r)) {
                int width = r.Right-r.Left, height = r.Bottom-r.Top;
                long area = (long)width * height;
                if (width > 200 && height > 200 && area > best) { best = area; result = hwnd; }
            }
            return true;
        };
        foreach (ProcessThread thread in process.Threads) {
            EnumThreadWindows((uint)thread.Id, visitor, IntPtr.Zero);
        }
        return result;
    }
}
'@

function Wait-LawKbPage([string]$Button, [string]$InputName, [string]$HiddenInput) {
    # AccessKit activates on demand. An initial empty tree is not conclusive.
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 200
        if ($app.HasExited) { throw 'Desktop exited before the UIA check' }
        # RootElement is the active desktop, not necessarily the synthetic app's desktop.
        # Resolve only the owned target window; never activate or switch desktops.
        $handle = [LawKbTestWindow]::Find($app)
        if ($handle -eq [IntPtr]::Zero) { continue }
        $window = $element::FromHandle($handle)
        if (!$window -or $window.Current.ProcessId -ne $DesktopProcessId) { continue }
        $nodes = $window.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        $action = $null
        $hasInput = $false
        $inactive = $false
        foreach ($node in $nodes) {
            $info = $node.Current
            if ($info.Name -eq $HiddenInput) { $inactive = $true }
            if ($info.Name -eq $InputName -and $info.ControlType -eq $control::Edit -and $info.IsKeyboardFocusable) {
                $hasInput = $true
            }
            if ($info.Name -eq $Button -and $info.ControlType -eq $control::Button -and $info.IsKeyboardFocusable) {
                $action = $node
            }
        }
        if ($action -and $hasInput -and !$inactive) { return $action }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Expected active controls for $Button and $InputName, without $HiddenInput"
}

# The UIA provider exposes an input's actual placeholder via HelpText,
# separately from its localized accessible name and editable Value.
function Find-LawKbEdit([string]$Name) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        if ($app.HasExited) { throw "Desktop exited waiting for input '$Name'" }
        $handle = [LawKbTestWindow]::Find($app)
        if ($handle -ne [IntPtr]::Zero) {
            $window = $element::FromHandle($handle)
            if ($window -and $window.Current.ProcessId -eq $DesktopProcessId) {
                foreach ($node in $window.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
                    $info = $node.Current
                    if ($info.Name -eq $Name -and $info.ControlType -eq $control::Edit -and $info.IsKeyboardFocusable) {
                        return $node
                    }
                }
            }
        }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Expected focusable input '$Name'"
}

function Set-LawKbPlaceholderDraft([string]$Name, [string]$Text) {
    $patternId = [System.Windows.Automation.ValuePattern]::Pattern
    (Find-LawKbEdit $Name).GetCurrentPattern($patternId).SetValue($Text)
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    do {
        Start-Sleep -Milliseconds 150
        $field = Find-LawKbEdit $Name
        if ($field.GetCurrentPattern($patternId).Current.Value -eq $Text) { return }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Synthetic draft for '$Name' did not settle"
}

function Assert-LawKbPlaceholder([string]$Name, [string]$Expected) {
    $field = Find-LawKbEdit $Name
    $patternId = [System.Windows.Automation.ValuePattern]::Pattern
    $original = $field.GetCurrentPattern($patternId).Current.Value
    # A filled input may not expose its placeholder. Clear only the synthetic
    # test draft, never submit, then restore its exact original value.
    $restore = ![string]::IsNullOrEmpty($original)
    try {
        if ($restore) { Set-LawKbPlaceholderDraft $Name '' }
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        do {
            $actual = (Find-LawKbEdit $Name).Current.HelpText
            if ($actual -eq $Expected) { return }
            Start-Sleep -Milliseconds 150
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Input '$Name' has wrong placeholder: expected '$Expected', got '$actual'"
    } finally {
        if ($restore) { Set-LawKbPlaceholderDraft $Name $original }
    }
}

function Invoke-LawKbCategory([string]$Name) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        if ($app.HasExited) { throw "Desktop exited waiting for category '$Name'" }
        $handle = [LawKbTestWindow]::Find($app)
        if ($handle -ne [IntPtr]::Zero) {
            $window = $element::FromHandle($handle)
            if ($window -and $window.Current.ProcessId -eq $DesktopProcessId) {
                foreach ($node in $window.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
                    $info = $node.Current
                    if ($info.Name -ne $Name -or $info.ControlType -ne $control::TreeItem) { continue }
                    $pattern = $null
                    if ($node.TryGetCurrentPattern($invoke, [ref]$pattern)) {
                        $pattern.Invoke()
                        return
                    }
                    if ($node.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pattern)) {
                        $pattern.Select()
                        return
                    }
                    throw "Category '$Name' has no native invoke or selection pattern"
                }
            }
        }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Expected native settings category '$Name'"
}

$settings = Wait-LawKbPage '设置' '输入法律问题' '工作区目录'
Assert-LawKbPlaceholder '输入法律问题' '继续追问，或提出新的法律问题…'
Assert-LawKbPlaceholder '查找会话' '搜索对话'
$settings.GetCurrentPattern($invoke).Invoke()
$null = Wait-LawKbPage '返回对话' '工作区目录' '输入法律问题'
Assert-LawKbPlaceholder '搜索设置' '搜索设置'
Assert-LawKbPlaceholder '工作区目录' '工作区目录（如 ./my-law-library）'
Assert-LawKbPlaceholder '导入文件' '本地文档路径（如 .md 或 .txt）'
Assert-LawKbPlaceholder '法域' '法域（如 cn）'
Assert-LawKbPlaceholder '来源' '来源 ID（如 china-laws）'
Assert-LawKbPlaceholder '包含标签' '包含标签（逗号分隔）'
Assert-LawKbPlaceholder '排除标签' '排除标签（逗号分隔）'

# A reported state is not enough: assistive clients call Expand/Collapse, not Invoke.
# Observe both the state and the editor in a fresh tree before issuing the next action.
function Wait-LawKbJsonDisclosure([bool]$Open) {
    $buttonName = if ($Open) { '收起 JSON 编辑' } else { '查看或编辑 JSON' }
    $state = if ($Open) { 'Expanded' } else { 'Collapsed' }
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        if ($app.HasExited) { throw 'Desktop exited during UIA disclosure check' }
        try {
            $handle = [LawKbTestWindow]::Find($app)
            if ($handle -ne [IntPtr]::Zero) {
                $window = $element::FromHandle($handle)
                if ($window -and $window.Current.ProcessId -eq $DesktopProcessId) {
                    $pattern = $null
                    $editor = $false
                    foreach ($node in $window.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
                        $info = $node.Current
                        if ($info.ControlType -eq $control::Edit -and $info.Name -eq '法名解析 · 弱后缀 高级 JSON') { $editor = $true }
                        if ($info.ControlType -eq $control::Button -and $info.Name -eq $buttonName) {
                            $candidate = $null
                            if ($node.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$candidate) -and
                                [string]$candidate.Current.ExpandCollapseState -eq $state) { $pattern = $candidate }
                        }
                    }
                    if ($pattern -and $editor -eq $Open) { return $pattern }
                }
            }
        } catch [System.Windows.Automation.ElementNotAvailableException] {
            # A redraw may invalidate an observation. Never repeat an action on this basis.
        }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Native disclosure did not settle: expected $state, editor visible=$Open"
}

Set-LawKbPlaceholderDraft '搜索设置' 'weak_suffixes'
(Wait-LawKbJsonDisclosure $false).Expand()
(Wait-LawKbJsonDisclosure $true).Collapse()
$null = Wait-LawKbJsonDisclosure $false
Set-LawKbPlaceholderDraft '搜索设置' ''
Write-Output 'PASS: native Expand and Collapse control the filtered JSON editor'

Invoke-LawKbCategory '模型与生成'
Assert-LawKbPlaceholder '本地嵌入模型包目录' '嵌入模型包目录（选填，留空用默认）'
Assert-LawKbPlaceholder '模型服务地址' 'OpenAI 兼容地址（如 https://api.example.com/v1）'
Assert-LawKbPlaceholder '模型 ID' '模型 ID（按服务配置填写）'
Assert-LawKbPlaceholder 'API 密钥环境变量名' '环境变量名（勿填 API 密钥）'

Invoke-LawKbCategory '索引与备份'
Assert-LawKbPlaceholder '备份父目录' '现有备份父目录（新建 lawkb-backup-…）'
Assert-LawKbPlaceholder '待恢复备份目录' '待恢复的 lawkb-backup-… 目录'
Assert-LawKbPlaceholder '恢复目标父目录' '现有恢复父目录（新建 lawkb-restored-…）'

Invoke-LawKbCategory '工作区与资料'
$back = Wait-LawKbPage '返回对话' '工作区目录' '输入法律问题'
$back.GetCurrentPattern($invoke).Invoke()
$null = Wait-LawKbPage '设置' '输入法律问题' '工作区目录'
Write-Output 'PASS: UIA roles, focusability, isolation, localized input placeholders and InvokePattern round trip'

# Real UIA activation must remain safe after adding multiple dynamically rendered
# citations and multiple notes. Driver-only finds do not activate AccessKit.
if ($MultiEvidenceQuery) {
    $value = [System.Windows.Automation.ValuePattern]::Pattern
    function Test-LawKbTransientUia($ErrorRecord) {
        $exception = $ErrorRecord.Exception
        while ($exception) {
            if ($exception -is [System.Windows.Automation.ElementNotAvailableException] -or
                ($exception -is [System.Runtime.InteropServices.COMException] -and $exception.HResult -eq -2147220991)) {
                return $true
            }
            $exception = $exception.InnerException
        }
        return $false
    }
    function Get-LawKbControlSnapshot([string]$Name, $Type, [bool]$RequireEnabled = $true) {
        if ($app.HasExited) { throw "Desktop exited waiting for '$Name'" }
        $matches = @()
        try {
            $handle = [LawKbTestWindow]::Find($app)
            if ($handle -ne [IntPtr]::Zero) {
                $window = $element::FromHandle($handle)
                if ($window -and $window.Current.ProcessId -eq $DesktopProcessId) {
                    $nodes = $window.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
                    if ($nodes -and $nodes.Count -gt 0) {
                        foreach ($node in $nodes) {
                            $info = $node.Current
                            if ($info.Name -eq $Name -and $info.ControlType -eq $Type -and
                                (!$RequireEnabled -or $info.IsEnabled)) { $matches += $node }
                        }
                        return [pscustomobject]@{ Ready = $true; Matches = $matches }
                    }
                }
            }
        } catch {
            if (!(Test-LawKbTransientUia $_)) { throw }
        }
        return [pscustomobject]@{ Ready = $false; Matches = @() }
    }
    function Wait-LawKbControls([string]$Name, $Type, [int]$Minimum = 1) {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        do {
            $snapshot = Get-LawKbControlSnapshot $Name $Type
            if ($snapshot.Ready -and $snapshot.Matches.Count -ge $Minimum) { return $snapshot.Matches }
            Start-Sleep -Milliseconds 150
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Expected $Minimum native controls named '$Name'"
    }
    function Wait-LawKbControlAbsent([string]$Name, $Type) {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        $settled = 0
        do {
            $snapshot = Get-LawKbControlSnapshot $Name $Type $false
            if ($snapshot.Ready -and $snapshot.Matches.Count -eq 0) {
                $settled += 1
                if ($settled -ge 2) { return }
            } else { $settled = 0 }
            Start-Sleep -Milliseconds 150
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Native control '$Name' did not close"
    }
    function Wait-LawKbPattern([string]$Name, $Type, $PatternId) {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        do {
            $snapshot = Get-LawKbControlSnapshot $Name $Type
            if ($snapshot.Ready -and $snapshot.Matches.Count -gt 0) {
                try {
                    $pattern = $null
                    if ($snapshot.Matches[0].TryGetCurrentPattern($PatternId, [ref]$pattern) -and $null -ne $pattern) {
                        return $pattern
                    }
                } catch {
                    if (!(Test-LawKbTransientUia $_)) { throw }
                }
            }
            Start-Sleep -Milliseconds 150
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Native control '$Name' never supplied its required UIA pattern"
    }
    function Invoke-LawKbButton([string]$Name) {
        # Retry observing a fresh pattern, never a potentially completed action.
        $pattern = Wait-LawKbPattern $Name $control::Button $invoke
        $pattern.Invoke()
    }
    function Set-LawKbValue([string]$Name, [string]$Text) {
        $pattern = Wait-LawKbPattern $Name $control::Edit $value
        $pattern.SetValue($Text)
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        do {
            Start-Sleep -Milliseconds 150
            try {
                $actual = (Wait-LawKbPattern $Name $control::Edit $value).Current.Value
                if ($actual -eq $Text) { return }
            } catch {
                if (!(Test-LawKbTransientUia $_)) { throw }
            }
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Native value not retained for '$Name': expected '$Text', got '$actual'"
    }
    function Get-ReaderContent([string]$PreviousBody = '') {
        # Only accept a complete, coherent, fresh reader snapshot. A UIA element
        # or DocumentRange can be temporarily invalidated by page transitions.
        $textPattern = [System.Windows.Automation.TextPattern]::Pattern
        $walker = [System.Windows.Automation.TreeWalker]::ContentViewWalker
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        $lastReason = 'No complete native source body yet'
        do {
            $snapshot = Get-LawKbControlSnapshot '权威原文，按 Escape 返回引用' $control::Group
            if ($snapshot.Ready -and $snapshot.Matches.Count -gt 0) {
                try {
                    $reader = $snapshot.Matches[0]
                    $names = @()
                    $bodies = @()
                    $node = $walker.GetFirstChild($reader)
                    while ($node) {
                        $info = $node.Current
                        if ($info.ControlType -eq $control::Text) {
                            $names += $info.Name
                            if ($info.IsKeyboardFocusable) { throw 'Reader text must not add a Tab stop' }
                            $pattern = $null
                            if ($node.TryGetCurrentPattern($textPattern, [ref]$pattern) -and $null -ne $pattern) {
                                $document = $pattern.DocumentRange
                                if ($null -ne $document) {
                                    $runtimeId = $node.GetRuntimeId() -join ','
                                    if ($runtimeId) {
                                        $bodies += [pscustomobject]@{ Body = $document.GetText(-1); Name = $info.Name;
                                                                       RuntimeId = $runtimeId; Pattern = $pattern }
                                    }
                                }
                            }
                        }
                        $node = $walker.GetNextSibling($node)
                    }
                    if ($bodies.Count -eq 1 -and $bodies[0].Body -cne $PreviousBody) {
                        $actual = $bodies[0]
                        $expected = @($readerExpected | Where-Object { $_.text -ceq $actual.Body })
                        if ($expected.Count -eq 1) {
                            $record = $expected[0]
                            $titleIndex = [Array]::IndexOf($names, $record.document_title)
                            $bodyIndex = [Array]::IndexOf($names, $actual.Name)
                            $status = switch ($record.authority_status) {
                                'effective' { '资料标记为有效' }
                                'not_yet_effective' { '资料标记为尚未生效' }
                                'repealed_or_amended' { '资料标记为已废止或修订' }
                                'unknown' { '效力未知' }
                                'conflicting' { '效力冲突' }
                                default { throw 'Unexpected authority status in source expectations' }
                            }
                            $identifier = "版本 $($record.version_id) · 块 $($record.block_id) · 来源 $($record.source_id) · $status"
                            if ($titleIndex -lt 0 -or $bodyIndex -lt ($titleIndex + 2)) {
                                $lastReason = 'Source title, heading and body not yet in reading order'
                            } elseif ($actual.Name -cne $actual.Body) {
                                $lastReason = 'Source body name/text mismatch'
                            } elseif (@($names | Where-Object { $_ -ceq $identifier }).Count -ne 1) {
                                $lastReason = 'Native source body does not match its exact version, block, source and status'
                            } else {
                                $document = $actual.Pattern.DocumentRange
                                $range = if ($null -ne $document) { $document.Clone() } else { $null }
                                if ($null -ne $range) {
                                    $range.ExpandToEnclosingUnit([System.Windows.Automation.Text.TextUnit]::Character)
                                    $null = $range.Move([System.Windows.Automation.Text.TextUnit]::Character, 1)
                                    if ($actual.Body.Length -le 1 -or $range.GetText(-1)) { return $actual }
                                    $lastReason = 'Source TextPattern does not support character navigation'
                                } else { $lastReason = 'DocumentRange was temporarily unavailable' }
                            }
                        } else { $lastReason = 'Native source body differs from both exact expectations' }
                    }
                } catch {
                    if (!(Test-LawKbTransientUia $_)) { throw }
                    $lastReason = 'Native reader element temporarily unavailable during layout'
                }
            }
            Start-Sleep -Milliseconds 150
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Reader did not expose a complete expected source via native TextPattern: $lastReason"
    }
    $readerExpected = @()
    if ($ReaderExpectationsPath) {
        $readerExpected = Get-Content -Raw -Encoding UTF8 -LiteralPath $ReaderExpectationsPath | ConvertFrom-Json
        if ($readerExpected.Count -ne 2) { throw 'Expected two distinct synthetic source blocks' }
    }
    Set-LawKbValue '输入法律问题' $MultiEvidenceQuery
    Invoke-LawKbButton '混合检索'
    $null = @(Wait-LawKbControls '原文 2' $control::Button)[0]
    Invoke-LawKbButton '原文 1'
    if ($ReaderExpectationsPath) {
        $original = Get-ReaderContent
        Invoke-LawKbButton '下一条引用'
        $second = Get-ReaderContent $original.Body
        if ($second.RuntimeId -eq $original.RuntimeId) { throw 'Two source blocks share an accessibility ID' }
        Invoke-LawKbButton '上一条引用'
        $back = Get-ReaderContent $second.Body
        if ($back.Body -cne $original.Body -or $back.RuntimeId -ne $original.RuntimeId) {
            throw 'Source content or ID did not return to the original citation'
        }
        Invoke-LawKbButton '关闭原文'
        Wait-LawKbControlAbsent '权威原文，按 Escape 返回引用' $control::Group
        Invoke-LawKbButton '原文 1'
        $reopened = Get-ReaderContent
        if ($reopened.Body -cne $original.Body -or $reopened.RuntimeId -ne $original.RuntimeId) {
            throw 'Reopened source differs from its original native text content or ID'
        }
        Write-Output 'PASS: scoped UIA source title/heading, complete TextPattern, exact version/block/source/status, paging, reopen and non-focusable text'
    }
    Invoke-LawKbButton '记笔记'
    Assert-LawKbPlaceholder '条文笔记' '输入条文笔记或修订内容'
    for ($i = 1; $i -le 2; $i++) {
        $text = "隔离 UIA 合成笔记 $i`n第二行  保留空格"
        Set-LawKbValue '条文笔记' $text
        Invoke-LawKbButton '保存笔记'
        $null = @(Wait-LawKbControls '追加修订' $control::Button $i)
        # A new revision row alone must not count if it does not show this exact body.
        $null = @(Wait-LawKbControls "[已定位] $text" $control::Text)
    }
    Invoke-LawKbButton '关闭原文'
    Wait-LawKbControlAbsent '权威原文，按 Escape 返回引用' $control::Group
    $null = @(Wait-LawKbControls '原文 2' $control::Button)[0]
    Write-Output 'PASS: live UIA multi-evidence tree, citation, two saved notes and return'
}
