param([Parameter(Mandatory)][int]$DesktopProcessId,
      [string]$MultiEvidenceQuery = '')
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

$settings = Wait-LawKbPage '设置' '输入法律问题' 'Workspace directory'
$settings.GetCurrentPattern($invoke).Invoke()
$back = Wait-LawKbPage '返回对话' 'Workspace directory' '输入法律问题'
$back.GetCurrentPattern($invoke).Invoke()
$null = Wait-LawKbPage '设置' '输入法律问题' 'Workspace directory'
Write-Output 'PASS: UIA roles, focusability, isolation and InvokePattern round trip'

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
    Set-LawKbValue '输入法律问题' $MultiEvidenceQuery
    $search = @(Wait-LawKbControls '混合检索' $control::Button)[0]
    $search.GetCurrentPattern($invoke).Invoke()
    $null = @(Wait-LawKbControls '原文 2' $control::Button)[0]
    $first = @(Wait-LawKbControls '原文 1' $control::Button)[0]
    $first.GetCurrentPattern($invoke).Invoke()
    $note = @(Wait-LawKbControls '记笔记' $control::Button)[0]
    $note.GetCurrentPattern($invoke).Invoke()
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
