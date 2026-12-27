param([Parameter(Mandatory)][int]$DesktopProcessId)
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

function Wait-LawKbPage([string]$Button, [string]$InputName, [string]$HiddenInput) {
    # AccessKit activates on demand. An initial empty tree is not conclusive.
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 200
        if ($app.HasExited) { throw 'Desktop exited before the UIA check' }
        $window = $element::RootElement.FindFirst($scope::Children, $ownerCondition)
        if (!$window) { continue }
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

$ownerCondition = New-Object System.Windows.Automation.PropertyCondition($element::ProcessIdProperty, [int]$app.Id)
$settings = Wait-LawKbPage '设置' '输入法律问题' 'Workspace directory'
$settings.GetCurrentPattern($invoke).Invoke()
$back = Wait-LawKbPage '返回对话' 'Workspace directory' '输入法律问题'
$back.GetCurrentPattern($invoke).Invoke()
$null = Wait-LawKbPage '设置' '输入法律问题' 'Workspace directory'
Write-Output 'PASS: UIA roles, focusability, isolation and InvokePattern round trip'
