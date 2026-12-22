<#
Registers (or removes) the Mimi helper for Chrome and Edge, for developing browser autofill. See docs/autofill.md.

  pwsh tools/autofill-dev.ps1 [-HostPath <path to mimi-host.exe>]    register for the current user
  pwsh tools/autofill-dev.ps1 -Remove                            undo it

It writes a manifest and a small wrapper (.cmd) into target/autofill-dev and one registry value under
HKCU\Software\Google\Chrome\NativeMessagingHosts and one under ...\Microsoft\Edge\... Nothing else is touched.
#>
param(
    [string]$HostPath = (Join-Path $PSScriptRoot '..\target\debug\mimi-host.exe'),
    [switch]$Remove
)
$ErrorActionPreference = 'Stop'
$name = 'com.codegator.mimi'
# The extension's ID follows from the `key` in extension/manifest.json.
$extensionId = 'jjgmjfajnccfgpbjancpfoflmpapkfia'
$keys = @(
    "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$name",
    "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\$name"
)
$dir = Join-Path $PSScriptRoot '..\target\autofill-dev'

if ($Remove) {
    foreach ($key in $keys) { if (Test-Path $key) { Remove-Item $key } }
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    'Removed.'
    return
}
$exe = (Resolve-Path $HostPath).Path
New-Item -ItemType Directory -Force $dir | Out-Null
$dir = (Resolve-Path $dir).Path
# The browser starts this wrapper, which points the helper at the scratch key folder that the test Mimi
# (tools\autofill-try.cmd) uses, so that nothing is written to the real %APPDATA%\Mimi.
$wrapper = Join-Path $dir 'mimi-host.cmd'
Set-Content -Encoding ascii $wrapper "@echo off`r`nset MIMI_AUTOFILL_KEY_DIR=$dir\key`r`n`"$exe`""
$manifest = Join-Path $dir "$name.json"
[ordered]@{
    name            = $name
    description     = 'Mimi autofill helper (prototype)'
    path            = $wrapper
    type            = 'stdio'
    allowed_origins = @("chrome-extension://$extensionId/")
} | ConvertTo-Json | Set-Content -Encoding ascii $manifest
foreach ($key in $keys) {
    New-Item -Force $key | Out-Null
    Set-ItemProperty $key '(default)' $manifest
}
"Registered $exe for extension $extensionId (Chrome and Edge)."
