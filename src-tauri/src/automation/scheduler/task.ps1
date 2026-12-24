$ErrorActionPreference = 'Stop'
# Never return raw CIM diagnostics, which can include paths and account names.
$failureStage = 10
trap { exit $failureStage }
Import-Module ($PSHOME + '\Modules\ScheduledTasks')
$failureStage = 11
$identity = [System.Security.Principal.WindowsIdentity]::GetCurrent()
$name = 'io.n8n.uaw.v1.wake.' + $identity.User.Value
$marker = 'Managed by UAW v1'
function Get-WakeTask {
    Get-ScheduledTask -TaskPath '\' | Where-Object { $_.TaskName -eq $name }
}
$existing = Get-WakeTask
if ($existing -and ($existing.Description -ne $marker -or $existing.Actions.Count -ne 1 -or
                   $existing.Actions[0].Arguments -ne '--run-due')) {
    exit 2
}
if (!$env:UAW_WORKER) {
    $failureStage = 13
    if ($existing) {
        if ($env:UAW_UNINSTALL -and $existing.Actions[0].Execute -ne $env:UAW_UNINSTALL) { exit 2 }
        if ($existing.State -eq 'Running') { exit 13 }
        Unregister-ScheduledTask -InputObject $existing -Confirm:$false
        if (Get-WakeTask) { exit 13 }
    }
    exit 0
}
# Re-registering an unchanged job would postpone its next wake.
if ($existing -and $existing.State -ne 'Disabled' -and
    $existing.Actions[0].Execute -eq $env:UAW_WORKER -and
    $existing.Principal.LogonType -eq 'Interactive' -and
    $existing.Triggers[0].Repetition.Interval -eq 'PT1M') {
    exit 0
}
$failureStage = 12
$action = New-ScheduledTaskAction -Execute $env:UAW_WORKER -Argument '--run-due'
$principal = New-ScheduledTaskPrincipal -UserId $identity.Name -LogonType Interactive -RunLevel Limited
$trigger = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(1) -RepetitionInterval (New-TimeSpan -Minutes 1)
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
$task = @{
    TaskName = $name
    TaskPath = '\'
    Description = $marker
    Action = $action
    Principal = $principal
    Trigger = $trigger
    Settings = $settings
}
if ($existing) { $task.Force = $true }
Register-ScheduledTask @task | Out-Null
$check = Get-WakeTask
if (!$check -or $check.State -eq 'Disabled' -or $check.Actions[0].Execute -ne $env:UAW_WORKER -or
    $check.Triggers[0].Repetition.Interval -ne 'PT1M') { exit 12 }
exit 0
