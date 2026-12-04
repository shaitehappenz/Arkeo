<#
.SYNOPSIS
  Register the Arkeo sync client as a Windows Scheduled Task on this machine.

.DESCRIPTION
  Runs `client.py --once` every few minutes (default 2) so this PC syncs with the
  central server on a timer — robust across reboots. Expects client.config.json
  to already exist next to client.py (copy it from client.config.example.json and
  set central_url + auth_token first).

.EXAMPLE
  ./install-client-task.ps1
  ./install-client-task.ps1 -IntervalMinutes 1
#>
param(
  [int]$IntervalMinutes = 2,
  [string]$TaskName = "ArkeoSyncClient"
)

$ErrorActionPreference = "Stop"
$syncDir = Split-Path -Parent $PSScriptRoot          # ...\sync
$client  = Join-Path $syncDir "client.py"
$config  = Join-Path $syncDir "client.config.json"

if (-not (Test-Path $config)) {
  throw "client.config.json not found in $syncDir. Copy client.config.example.json to client.config.json and edit it first."
}

# Locate a Python interpreter.
$python = $null
foreach ($c in @("py", "python")) {
  $cmd = Get-Command $c -ErrorAction SilentlyContinue
  if ($cmd) { $python = $cmd.Source; break }
}
if (-not $python) {
  $fallback = Join-Path $env:LOCALAPPDATA "Programs\Python\Python312\python.exe"
  if (Test-Path $fallback) { $python = $fallback }
}
if (-not $python) { throw "Python not found. Install Python 3 and re-run." }

Write-Host "Python:  $python"
Write-Host "Client:  $client"
Write-Host "Config:  $config"
Write-Host "Every:   $IntervalMinutes minute(s)"

$action = New-ScheduledTaskAction -Execute $python -Argument "`"$client`" --config `"$config`" --once"
$trigger = New-ScheduledTaskTrigger -Once -At (Get-Date) `
  -RepetitionInterval (New-TimeSpan -Minutes $IntervalMinutes)
$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -MultipleInstances IgnoreNew `
  -ExecutionTimeLimit (New-TimeSpan -Minutes 10)

Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger `
  -Settings $settings -Description "Arkeo document sync (runs client.py --once)" -Force | Out-Null

Write-Host "`nRegistered scheduled task '$TaskName'. It will run every $IntervalMinutes minute(s)."
Write-Host "Remove it later with:  Unregister-ScheduledTask -TaskName $TaskName -Confirm:`$false"
