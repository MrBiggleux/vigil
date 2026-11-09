$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Drawing

$cacheDir = '__CACHE_DIR__'
New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
$manifestPath = Join-Path $cacheDir 'manifest.json'

# Manifest : nom -> { spec (DisplayIcon) ; file (png) } du dernier passage
$manifest = @{}
if (Test-Path -LiteralPath $manifestPath) {
  try {
    (Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json).PSObject.Properties |
      ForEach-Object { $manifest[$_.Name] = $_.Value }
  } catch { }
}

$md5 = [System.Security.Cryptography.MD5]::Create()
$roots = @(
  'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
)

$seen = @{}
$out = New-Object System.Collections.Generic.List[object]
$newManifest = @{}

foreach ($item in Get-ItemProperty -Path $roots) {
  $name = $item.DisplayName
  if (-not $name -or $seen.ContainsKey($name)) { continue }
  $spec = $item.DisplayIcon
  if (-not $spec) { continue }
  $seen[$name] = $true

  $hash = [System.BitConverter]::ToString($md5.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($name))) -replace '-',''
  $fileName = $hash.Substring(0, 16) + '.png'
  $filePath = Join-Path $cacheDir $fileName

  # Cache valide (même DisplayIcon, PNG présent) : aucune extraction
  $cached = $manifest[$name]
  if ($cached -and $cached.spec -eq $spec -and (Test-Path -LiteralPath $filePath)) {
    $newManifest[$name] = @{ spec = $spec; file = $fileName }
    $out.Add([pscustomobject]@{ name = $name; path = $filePath })
    continue
  }

  # "C:\...\app.exe,0" -> C:\...\app.exe ; retire guillemets et variables d'env
  $path = $spec.Split(',')[0].Trim('"').Trim()
  $path = [System.Environment]::ExpandEnvironmentVariables($path)
  if (-not (Test-Path -LiteralPath $path)) { continue }
  $leaf = (Split-Path -Leaf $path).ToLowerInvariant()
  if ($leaf -eq 'msiexec.exe') { continue }

  try {
    $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($path)
    if (-not $icon) { continue }
    $bmp = $icon.ToBitmap()
    $bmp.Save($filePath, [System.Drawing.Imaging.ImageFormat]::Png)
    $newManifest[$name] = @{ spec = $spec; file = $fileName }
    $out.Add([pscustomobject]@{ name = $name; path = $filePath })
    $bmp.Dispose(); $icon.Dispose()
  } catch { }
}

ConvertTo-Json -InputObject $newManifest -Compress | Set-Content -LiteralPath $manifestPath -Encoding UTF8
ConvertTo-Json -InputObject @($out) -Compress
