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
Assert-LawKbPlaceholder '输入法律问题' '例如：劳动合同解除后经济补偿如何计算'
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
    function Wait-LawKbControls([string]$Name, $Type, [int]$Minimum = 1) {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        do {
            if ($app.HasExited) { throw "Desktop exited waiting for '$Name'" }
            $handle = [LawKbTestWindow]::Find($app)
            if ($handle -ne [IntPtr]::Zero) {
                $window = $element::FromHandle($handle)
                if ($window -and $window.Current.ProcessId -eq $DesktopProcessId) {
                    $matches = @()
                    foreach ($node in $window.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
                        $info = $node.Current
                        if ($info.Name -eq $Name -and $info.ControlType -eq $Type -and $info.IsEnabled) {
                            $matches += $node
                        }
                    }
                    if ($matches.Count -ge $Minimum) { return $matches }
                }
            }
            Start-Sleep -Milliseconds 150
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Expected $Minimum native controls named '$Name'"
    }
    function Set-LawKbValue([string]$Name, [string]$Text) {
        $field = @(Wait-LawKbControls $Name $control::Edit)[0]
        $field.GetCurrentPattern($value).SetValue($Text)
        # AccessKit dispatches the action to the GPUI thread asynchronously.
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        do {
            Start-Sleep -Milliseconds 150
            $field = @(Wait-LawKbControls $Name $control::Edit)[0]
            $actual = $field.GetCurrentPattern($value).Current.Value
            if ($actual -eq $Text) { return }
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Native value not retained for '$Name': expected '$Text', got '$actual'"
    }
    function Get-ReaderContent([string]$PreviousBody = '') {
        # Scope the native check to the source drawer. The chat's result
        # excerpt often contains the same sentence and is not evidence that
        # the original itself can be read.
        $textPattern = [System.Windows.Automation.TextPattern]::Pattern
        $walker = [System.Windows.Automation.TreeWalker]::ContentViewWalker
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        do {
            $reader = @(Wait-LawKbControls '权威原文，按 Escape 返回引用' $control::Group)[0]
            $names = @()
            $bodies = @()
            $node = $walker.GetFirstChild($reader)
            while ($node) {
                $info = $node.Current
                if ($info.ControlType -eq $control::Text) {
                    $names += $info.Name
                    if ($info.IsKeyboardFocusable) { throw 'Reader text must not add a Tab stop' }
                    $pattern = $null
                    if ($node.TryGetCurrentPattern($textPattern, [ref]$pattern)) {
                        $body = $pattern.DocumentRange.GetText(-1)
                        $bodies += [pscustomobject]@{
                            Body = $body
                            Name = $info.Name
                            RuntimeId = ($node.GetRuntimeId() -join ',')
                            Pattern = $pattern
                        }
                    }
                }
                $node = $walker.GetNextSibling($node)
            }
            # AccessKit's platform tree updates asynchronously when paging.
            if ($bodies.Count -eq 1 -and $bodies[0].Body -cne $PreviousBody) {
                $actual = $bodies[0]
                $expected = @($readerExpected | Where-Object { $_.text -ceq $actual.Body })
                if ($expected.Count -eq 1) {
                    $title = $expected[0].document_title
                    $titleIndex = [Array]::IndexOf($names, $title)
                    $bodyIndex = [Array]::IndexOf($names, $actual.Name)
                    if ($titleIndex -lt 0 -or $bodyIndex -lt ($titleIndex + 2)) {
                        throw 'Source title, heading and body must appear in reading order'
                    }
                    if ($actual.Name -cne $actual.Body) { throw 'Source body name/text mismatch' }
                    $record = $expected[0]
                    $status = switch ($record.authority_status) {
                        'effective' { '资料标记为有效' }
                        'not_yet_effective' { '资料标记为尚未生效' }
                        'repealed_or_amended' { '资料标记为已废止或修订' }
                        'unknown' { '效力未知' }
                        'conflicting' { '效力冲突' }
                        default { throw 'Unexpected authority status in source expectations' }
                    }
                    $identifier = "版本 $($record.version_id) · 块 $($record.block_id) · 来源 $($record.source_id) · $status"
                    if (@($names | Where-Object { $_ -ceq $identifier }).Count -ne 1) {
                        throw 'Native source text did not match its exact version, block, source and authority status'
                    }
                    $range = $actual.Pattern.DocumentRange.Clone()
                    $range.ExpandToEnclosingUnit([System.Windows.Automation.Text.TextUnit]::Character)
                    $null = $range.Move([System.Windows.Automation.Text.TextUnit]::Character, 1)
                    if ($actual.Body.Length -gt 1 -and !$range.GetText(-1)) {
                        throw 'Source TextPattern does not support character navigation'
                    }
                    return $actual
                }
            }
            Start-Sleep -Milliseconds 150
        } while ([DateTime]::UtcNow -lt $deadline)
        throw 'Reader content did not expose one complete expected source via native TextPattern'
    }
    $readerExpected = @()
    if ($ReaderExpectationsPath) {
        $readerExpected = Get-Content -Raw -Encoding UTF8 -LiteralPath $ReaderExpectationsPath | ConvertFrom-Json
        if ($readerExpected.Count -ne 2) { throw 'Expected two distinct synthetic source blocks' }
    }
    Set-LawKbValue '输入法律问题' $MultiEvidenceQuery
    $search = @(Wait-LawKbControls '混合检索' $control::Button)[0]
    $search.GetCurrentPattern($invoke).Invoke()
    $null = @(Wait-LawKbControls '原文 2' $control::Button)[0]
    $first = @(Wait-LawKbControls '原文 1' $control::Button)[0]
    $first.GetCurrentPattern($invoke).Invoke()
    if ($ReaderExpectationsPath) {
        $original = Get-ReaderContent
        $next = @(Wait-LawKbControls '下一条引用' $control::Button)[0]
        $next.GetCurrentPattern($invoke).Invoke()
        $second = Get-ReaderContent $original.Body
        if ($second.RuntimeId -eq $original.RuntimeId) { throw 'Two source blocks share an accessibility ID' }
        $previous = @(Wait-LawKbControls '上一条引用' $control::Button)[0]
        $previous.GetCurrentPattern($invoke).Invoke()
        $back = Get-ReaderContent $second.Body
        if ($back.Body -cne $original.Body -or $back.RuntimeId -ne $original.RuntimeId) {
            throw 'Source content or ID did not return to the original citation'
        }
        $close = @(Wait-LawKbControls '关闭原文' $control::Button)[0]
        $close.GetCurrentPattern($invoke).Invoke()
        $first = @(Wait-LawKbControls '原文 1' $control::Button)[0]
        $first.GetCurrentPattern($invoke).Invoke()
        $reopened = Get-ReaderContent
        if ($reopened.Body -cne $original.Body -or $reopened.RuntimeId -ne $original.RuntimeId) {
            throw 'Reopened source differs from its original native text content or ID'
        }
        Write-Output 'PASS: scoped UIA source title/heading, complete TextPattern, exact version/block/source/status, paging, reopen and non-focusable text'
    }
    $note = @(Wait-LawKbControls '记笔记' $control::Button)[0]
    $note.GetCurrentPattern($invoke).Invoke()
    Assert-LawKbPlaceholder '条文笔记' '输入条文笔记或修订内容'
    for ($i = 1; $i -le 2; $i++) {
        $text = "隔离 UIA 合成笔记 $i"
        Set-LawKbValue '条文笔记' $text
        $save = @(Wait-LawKbControls '保存笔记' $control::Button)[0]
        $save.GetCurrentPattern($invoke).Invoke()
        $null = @(Wait-LawKbControls '追加修订' $control::Button $i)
    }
    $close = @(Wait-LawKbControls '关闭原文' $control::Button)[0]
    $close.GetCurrentPattern($invoke).Invoke()
    $null = @(Wait-LawKbControls '原文 2' $control::Button)[0]
    Write-Output 'PASS: live UIA multi-evidence tree, citation, two saved notes and return'
}
