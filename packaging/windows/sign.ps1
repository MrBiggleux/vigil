# Signs Windows files with the code-signing certificate held in the repository
# secrets, when there is one; otherwise does nothing (unsigned builds work, but
# SmartScreen shows "Unknown publisher" and some managed PCs block them).
#
# Secrets (Settings > Secrets and variables > Actions):
#   WINDOWS_CERT_PFX       the certificate (.pfx), base64-encoded:
#                          [Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))
#   WINDOWS_CERT_PASSWORD  its password
#
# Usage: ./packaging/windows/sign.ps1 file1.exe [file2.exe ...]

param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Files)

$ErrorActionPreference = "Stop"

if (-not $env:WINDOWS_CERT_PFX) {
    Write-Host "No signing certificate (WINDOWS_CERT_PFX): leaving $($Files -join ', ') unsigned."
    exit 0
}

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } |
    Sort-Object FullName -Descending |
    Select-Object -First 1
if (-not $signtool) { throw "signtool.exe not found (Windows SDK)." }

$pfx = Join-Path $env:RUNNER_TEMP "signing.pfx"
[IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERT_PFX))
try {
    foreach ($f in $Files) {
        & $signtool.FullName sign /fd SHA256 /f $pfx /p $env:WINDOWS_CERT_PASSWORD `
            /tr http://timestamp.digicert.com /td SHA256 /d "Vigil" $f
        if ($LASTEXITCODE -ne 0) { throw "Signing $f failed." }
    }
} finally {
    Remove-Item $pfx -Force -ErrorAction SilentlyContinue
}
