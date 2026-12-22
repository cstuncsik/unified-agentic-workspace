# Opt-in Windows counterpart of scheduler.mjs. Use the signed-in account only.
$ErrorActionPreference = "Stop"
if ($env:OS -ne "Windows_NT") { throw "Windows Task Scheduler required" }
function Assert-UawQuit {
    if (Get-Process -Name uaw -ErrorAction SilentlyContinue) { throw "Quit UAW before this probe" }
}

Assert-UawQuit
$name = "uaw-probe-$([guid]::NewGuid())"
$marker = Join-Path ([IO.Path]::GetTempPath()) $name
# Only a generated file name goes into the task definition.
$command = "[IO.File]::WriteAllText([IO.Path]::Combine([IO.Path]::GetTempPath(), '$name'), 'fired')"
$exe = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$action = New-ScheduledTaskAction -Execute $exe -Argument "-NoProfile -NonInteractive -Command `"$command`""
$trigger = New-ScheduledTaskTrigger -Once -At (Get-Date).AddSeconds(15)
$task = Register-ScheduledTask -TaskName $name -Trigger $trigger -Action $action
try {
    $deadline = (Get-Date).AddSeconds(60)
    while (!(Test-Path -LiteralPath $marker) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 500
    }
    if (!(Test-Path -LiteralPath $marker)) { throw "Scheduled marker did not appear" }
    Assert-UawQuit
    Write-Output "Scheduled marker created with UAW quit"
} finally {
    Unregister-ScheduledTask -InputObject $task -Confirm:$false
    if (Test-Path -LiteralPath $marker) { Remove-Item -LiteralPath $marker }
}
