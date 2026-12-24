$ErrorActionPreference = 'Stop'
# Report only the failed operation. Native diagnostics can include user data.
$failureStage = 10
trap { exit $failureStage }
$service = [Activator]::CreateInstance([Type]::GetTypeFromProgID('Schedule.Service'))
$service.Connect()
$folder = $service.GetFolder('\')
$identity = [System.Security.Principal.WindowsIdentity]::GetCurrent()
$sid = $identity.User.Value
$name = 'io.n8n.uaw.v1.wake.' + $sid
$marker = 'Managed by UAW v1'

# Include hidden jobs in conflict detection. Never overwrite an unrelated
# task, even if it appeared between discovery and a create-only registration.
function Get-WakeTask {
    foreach ($item in $folder.GetTasks(1)) {
        if ($item.Name -eq $name) { return $item }
    }
}
# Task Scheduler can return a local account name, domain-qualified name
# or SID for the same principal. Resolve it before checking ownership.
function Get-OwnerStatus($definition) {
    if ($definition.RegistrationInfo.Description -ne $marker) { return 20 }
    if ($definition.Actions.Count -ne 1 -or $definition.Actions.Item(1).Type -ne 0) { return 21 }
    if ($definition.Actions.Item(1).Arguments -ne '--run-due') { return 22 }
    $principal = $definition.Principal
    if ($principal.LogonType -ne 3 -or $principal.RunLevel -ne 0) { return 23 }
    if ($principal.UserId -ne $sid) {
        $account = [System.Security.Principal.NTAccount]::new($principal.UserId)
        if ($account.Translate([System.Security.Principal.SecurityIdentifier]).Value -ne $sid) { return 24 }
    }
    return 0
}
function Get-WorkerStatus($job) {
    if (!$job) { return 25 }
    if (!$job.Enabled) { return 26 }
    $definition = $job.Definition
    $owner = Get-OwnerStatus $definition
    if ($owner) { return $owner }
    if ($definition.Actions.Item(1).Path -ne $env:UAW_WORKER) { return 27 }
    if ($definition.Triggers.Count -ne 1) { return 28 }
    if ($definition.Triggers.Item(1).Repetition.Interval -ne 'PT1M') { return 29 }
    return 0
}

$failureStage = 11
$existing = Get-WakeTask
if ($existing -and (Get-OwnerStatus $existing.Definition)) { exit 2 }
if (!$env:UAW_WORKER) {
    $failureStage = 13
    if ($existing) {
        if ($env:UAW_UNINSTALL -and $existing.Definition.Actions.Item(1).Path -ne $env:UAW_UNINSTALL) { exit 2 }
        if ($existing.State -eq 4) { exit 13 } # TASK_STATE_RUNNING
        $folder.DeleteTask($name, 0)
        if (Get-WakeTask) { exit 13 }
    }
    exit 0
}
# Re-registering a matching task would postpone its next wake.
if ((Get-WorkerStatus $existing) -eq 0) { exit 0 }

$failureStage = 12
$definition = $service.NewTask(0)
$definition.RegistrationInfo.Description = $marker
$definition.Principal.UserId = $sid
$definition.Principal.LogonType = 3 # TASK_LOGON_INTERACTIVE_TOKEN
$definition.Principal.RunLevel = 0 # TASK_RUNLEVEL_LUA
$definition.Settings.Enabled = $true
$definition.Settings.StartWhenAvailable = $true
$definition.Settings.DisallowStartIfOnBatteries = $false
$definition.Settings.StopIfGoingOnBatteries = $false
$definition.Settings.MultipleInstances = 2 # TASK_INSTANCES_IGNORE_NEW
$trigger = $definition.Triggers.Create(1) # TASK_TRIGGER_TIME
$trigger.Enabled = $true
$trigger.StartBoundary = [DateTime]::Now.AddMinutes(1).ToString('s', [Globalization.CultureInfo]::InvariantCulture)
$trigger.Repetition.Interval = 'PT1M'
$action = $definition.Actions.Create(0) # TASK_ACTION_EXEC
$action.Path = $env:UAW_WORKER
$action.Arguments = '--run-due'
$flags = if ($existing) { 4 } else { 2 } # TASK_UPDATE or TASK_CREATE
$null = $folder.RegisterTaskDefinition($name, $definition, $flags, $sid, $null, 3)
$status = Get-WorkerStatus (Get-WakeTask)
exit $status
