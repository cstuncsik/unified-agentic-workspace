# Invoked by the ignored Rust OS wake probe only. One job, one disposable
# profile, no user task updates, and no fallback to the real app data.
$ErrorActionPreference = 'Stop'
$name = $env:UAW_PROBE_NAME
$worker = $env:UAW_PROBE_WORKER
$root = $env:UAW_PROBE_ROOT
if ($name -notmatch '^io\.n8n\.uaw\.probe\.[a-f0-9-]{36}$' -or
    $worker -notmatch '\\debug\\uaw\.exe$' -or
    !(Test-Path -LiteralPath (Join-Path $root 'v1\chat.sqlite'))) {
    throw 'Missing isolated debug worker fixture'
}
if (Get-Process -Name uaw -ErrorAction SilentlyContinue) { throw 'Quit UAW first' }
if (Get-ScheduledTask -TaskPath '\' | Where-Object { $_.TaskName -eq $name }) { throw 'Probe name in use' }

# Production runs the installed binary directly. Only this probe needs to
# pass UAW_TEST_DATA_DIR to a debug executable in a new task environment.
$body = "`$env:UAW_TEST_DATA_DIR = '" + $root.Replace("'", "''") + "'; & '" + $worker.Replace("'", "''") + "' --run-due; exit `$LASTEXITCODE"
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($body))
$exe = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$action = New-ScheduledTaskAction -Execute $exe -Argument "-NoProfile -WindowStyle Hidden -NonInteractive -EncodedCommand $encoded"
$start = Get-Date
$trigger = New-ScheduledTaskTrigger -Once -At $start.AddSeconds(10)
$principal = New-ScheduledTaskPrincipal -UserId ([System.Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Limited
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
$task = Register-ScheduledTask -TaskName $name -Action $action -Trigger $trigger -Principal $principal -Settings $settings
try {
    $deadline = (Get-Date).AddSeconds(60)
    do {
        Start-Sleep -Milliseconds 500
        $info = Get-ScheduledTaskInfo -TaskName $name
        if ($info.LastRunTime -ge $start -and $info.LastTaskResult -eq 0) { break }
    } while ((Get-Date) -lt $deadline)
    if ($info.LastRunTime -lt $start -or $info.LastTaskResult -ne 0) { throw 'Scheduled debug worker did not finish' }
    if (Get-Process -Name uaw -ErrorAction SilentlyContinue) { throw 'Worker did not exit' }
} finally {
    Unregister-ScheduledTask -InputObject $task -Confirm:$false
    if (Get-ScheduledTask -TaskPath '\' | Where-Object { $_.TaskName -eq $name }) { throw 'Probe cleanup failed' }
}
