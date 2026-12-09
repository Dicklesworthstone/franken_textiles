<#
FrankenTextiles installer for Windows PowerShell: ftx.exe and ftx-materials.exe, prebuilt for this PC.

  irm https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.ps1 | iex
  # with options: save it, then run it
  irm https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.ps1 -OutFile ftx-install.ps1
  powershell -ExecutionPolicy Bypass -File ftx-install.ps1 -BodyModel

Installs the newest release (built, checksummed and signed with dsr) for x64 or ARM64. Checks the archive
against the release's SHA256SUMS and, when minisign.exe is on PATH, its minisign signature; test-runs the
binaries on this PC, installs them and adds the directory to the user PATH. Git Bash / MSYS2: use install.sh.
Exit (when run with -File): 0 ok, 1 failed, 3 refused to replace a source build, 4 ftx ok but the body model
not installed; -Check: 0 current, 10 update available, 11 not installed, 12 a source build.
#>
param(
  [string]$Version = "",       # a release tag such as v0.1.0; default: the newest release
  [string]$Dest = "",          # default: $env:FTX_INSTALL_DIR or %LOCALAPPDATA%\Programs\franken_textiles\bin
  [switch]$BodyModel,          # also the Anny 0.6.1 body model (145 MiB) that drapes need
  [string]$ModelPath = "",     # default: $env:FTX_ANNY_MODEL or <home>\.cache\franken_textiles\anny-0.6.1-default.ftxbody
  [switch]$RequireSignature,   # refuse unless minisign.exe is on PATH and the release signature verifies
  [switch]$Check,              # report the installed build against the newest; install nothing
  [switch]$Force,              # reinstall when current; replace an ftx without build info (a source build)
  [switch]$NoPathUpdate
)

try {
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch { }

$Repo = "Dicklesworthstone/franken_textiles"
$Releases = "https://github.com/$Repo/releases"
$MinisignPublicKey = "RWTQoKUb0Ue4NsqTpPWnABCrIU0+m25zsMlbv6UcRClQ7jmRP3A7NmTB"   # dsr release key 36B847D11BA5A0D0
$ModelTag = "body-model-anny-0.6.1"
$ModelName = "anny-0.6.1-default.ftxbody"
$ModelSha256 = "8f0bb151ba19975437147d239b7ff237642a7fa63659a6fac49fa23c299a0915"   # tools/body-model/PIN.md
$ModelBytes = 152042752

function Write-Step([string]$Message) { Write-Host "-> $Message" -ForegroundColor Cyan }
function Write-Ok([string]$Message) { Write-Host "ok $Message" -ForegroundColor Green }
function Write-Warn([string]$Message) { Write-Host "warn $Message" -ForegroundColor Yellow }
function Get-Sha256([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Save-Url([string]$Url, [string]$OutFile) { Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $OutFile }

# ftx's own rule for its default model path: HOME, else USERPROFILE.
function Get-HomeDir { if ($env:HOME) { $env:HOME } else { $env:USERPROFILE } }

function Get-Target {
  $arch = $env:PROCESSOR_ARCHITECTURE
  if ($env:PROCESSOR_ARCHITEW6432) { $arch = $env:PROCESSOR_ARCHITEW6432 }
  try {   # an emulated x64 PowerShell on Windows on Arm still gets the native build
    if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq [System.Runtime.InteropServices.Architecture]::Arm64) { $arch = "ARM64" }
  } catch { }
  if ($env:PROCESSOR_IDENTIFIER -match "ARM") { $arch = "ARM64" }
  switch ($arch) {
    "AMD64" { return "x86_64-pc-windows-msvc" }
    "ARM64" { return "aarch64-pc-windows-msvc" }
    default { throw "No prebuilt ftx for Windows on $arch. Build it from source with cargo (see README)." }
  }
}

# The release tag to install: -Version (v added when missing), else the newest release's.
function Resolve-Release {
  if ($Version) { if ($Version -like "v*") { return $Version } else { return "v$Version" } }
  try {
    $latest = Invoke-RestMethod -UseBasicParsing -Uri "https://api.github.com/repos/$Repo/releases/latest"
    if ($latest.tag_name -like "v*") { return [string]$latest.tag_name }
  } catch { }
  throw "No published release at $Releases yet. Build from source with cargo (see README)."
}

# Checks the release's minisign signature when minisign.exe is on PATH; a present, failing signature refuses.
function Test-Signature([string]$File, [string]$Asset, [string]$Tag) {
  $minisign = Get-Command minisign -ErrorAction SilentlyContinue
  if (-not $minisign) {
    if ($RequireSignature) { throw "-RequireSignature: minisign is not on PATH." }
    return
  }
  try { Save-Url "$Releases/download/$Tag/$Asset.minisig" "$File.minisig" } catch {
    if ($RequireSignature) { throw "-RequireSignature: no minisign signature for $Asset in $Tag." }
    Write-Warn "no minisign signature for $Asset; relying on SHA-256"
    return
  }
  $ErrorActionPreference = "Continue"
  & $minisign.Source -Vm $File -x "$File.minisig" -P $MinisignPublicKey *> $null
  if ($LASTEXITCODE -ne 0) { throw "minisign signature check failed for ${Asset}: not installing it." }
  Write-Ok "minisign signature verified: $Asset"
}

# The first line of `EXE --version`, or $null when it fails or cannot start (wrong architecture). The output
# is collected before it is cut: `| Select-Object -First 1` can stop the process early.
function Get-VersionLine([string]$Exe) {
  $ErrorActionPreference = "Continue"
  try { $out = @(& $Exe --version 2>$null); $code = $LASTEXITCODE } catch { return $null }
  if ($code -ne 0 -or $out.Count -eq 0) { return $null }
  return [string]$out[0]
}

# An ftx that does not start here counts as not installed, as in install.sh.
function Get-Installed([string]$Exe) {
  if (-not (Test-Path -LiteralPath $Exe)) { return $null }
  return Get-VersionLine $Exe
}

# "ftx 0.1.0 (release …)" or "(source …)" -> "0.1.0"; a plain cargo build names no build -> $null.
function Get-BuildVersion([string]$VersionLine) {
  if ($VersionLine -match "^ftx (\S+) \((release|source) ") { return $Matches[1] }
  return $null
}

# Runs the unpacked binaries on this PC before anything is replaced: a wrong architecture or a missing
# runtime fails here, not in the user's first fitting.
function Test-Build([string]$Dir, [string]$Tmp) {
  $ErrorActionPreference = "Continue"
  $ftx = Join-Path $Dir "ftx.exe"
  $line = Get-VersionLine $ftx
  if (-not $line) { return $null }
  $id = [guid]::NewGuid().ToString("N")
  $m = Join-Path $Tmp "smoke-$id.json"
  try {
    & $ftx measure reference --stature-mm 920 --age-months 30 --out $m *> $null
    if ($LASTEXITCODE -ne 0) { return $null }
    & $ftx draft zouave_bolero --measurements $m --ws (Join-Path $Tmp "smoke-ws-$id") *> $null
    if ($LASTEXITCODE -ne 0) { return $null }
    & (Join-Path $Dir "ftx-materials.exe") --help *> $null
    if ($LASTEXITCODE -ne 0) { return $null }
  } catch { return $null }
  return $line
}

function Install-Model([string]$Tmp) {
  $target = $ModelPath
  if (-not $target) { $target = $env:FTX_ANNY_MODEL }
  if (-not $target) { $target = Join-Path (Get-HomeDir) ".cache\franken_textiles\$ModelName" }
  if ((Test-Path -LiteralPath $target) -and (Get-Item -LiteralPath $target).Length -gt 0) {
    if ((Get-Sha256 $target) -eq $ModelSha256) { Write-Ok "body model already present: $target"; return $true }
    Write-Warn "$target exists but is not the admitted Anny 0.6.1 conversion; leaving it (choose -ModelPath)"
    return $false
  }
  Write-Step "downloading the Anny 0.6.1 body model (145 MiB)"
  $file = Join-Path $Tmp $ModelName
  try { Save-Url "$Releases/download/$ModelTag/$ModelName" $file } catch {
    Write-Warn "body model not downloadable; convert it per tools/body-model/PIN.md, or set FTX_ANNY_MODEL"
    return $false
  }
  if ((Get-Item -LiteralPath $file).Length -ne $ModelBytes) { throw "Body model has the wrong size." }
  if ((Get-Sha256 $file) -ne $ModelSha256) { throw "Body model SHA-256 differs from tools/body-model/PIN.md." }
  New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
  Move-Item -LiteralPath $file -Destination $target -Force
  Write-Ok "body model installed: $target (SHA-256 matches the pin)"
  $default = Join-Path (Get-HomeDir) ".cache\franken_textiles\$ModelName"
  if ($target -ne $default -and $env:FTX_ANNY_MODEL -ne $target) {
    Write-Warn "not the default path: set FTX_ANNY_MODEL=$target (or pass --model)"
  }
  return $true
}

function Invoke-Main {
  if (-not $Dest) {
    $script:Dest = if ($env:FTX_INSTALL_DIR) { $env:FTX_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\franken_textiles\bin" }
  }
  $exe = Join-Path $Dest "ftx.exe"
  $tmp = Join-Path ([IO.Path]::GetTempPath()) ("ftx-install-" + [guid]::NewGuid().ToString("N"))
  New-Item -ItemType Directory -Force -Path $tmp | Out-Null
  try {
    $target = Get-Target
    $current = Get-Installed $exe
    $currentVersion = if ($current) { Get-BuildVersion $current } else { $null }

    if ($Check) {
      $tag = Resolve-Release
      if (-not $current) { Write-Host "not installed in $Dest; newest: $tag"; return 11 }
      if (-not $currentVersion) { Write-Host "$current at $Dest is a source build (no build info); newest: $tag"; return 12 }
      if ("v$currentVersion" -eq $tag) { Write-Host "current: $current"; return 0 }
      Write-Host "update available: $current -> $tag"; return 10
    }
    if ($current -and -not $currentVersion -and -not $Force) {
      Write-Warn "$exe is a source build ($current, no build info): leaving it in place"
      Write-Warn "rerun with -Force to replace it, or -Dest DIR to install elsewhere"
      if ($BodyModel) { [void](Install-Model $tmp) }
      return 3
    }

    $tag = Resolve-Release
    $modelOk = $true
    if ($currentVersion -and "v$currentVersion" -eq $tag -and -not $Force) {
      Write-Ok "already current: $current ($Dest)"
      if ($BodyModel) { $modelOk = Install-Model $tmp }
      if ($modelOk) { return 0 } else { return 4 }
    }

    $asset = "ftx-$target.zip"
    $sums = Join-Path $tmp "SHA256SUMS"
    try { Save-Url "$Releases/download/$tag/SHA256SUMS" $sums } catch { throw "SHA256SUMS missing from $tag." }
    Write-Step "downloading $asset ($tag)"
    $zip = Join-Path $tmp $asset
    try { Save-Url "$Releases/download/$tag/$asset" $zip } catch { throw "No $asset in $tag. Build from source with cargo (see README)." }
    $want = $null
    foreach ($row in Get-Content -LiteralPath $sums) {
      $parts = $row.Trim() -split "\s+", 2
      if ($parts.Count -eq 2 -and $parts[1].TrimStart("*") -eq $asset) { $want = $parts[0].ToLowerInvariant() }
    }
    if (-not $want) { throw "$asset is not listed in SHA256SUMS." }
    $got = Get-Sha256 $zip
    if ($got -ne $want) { throw "SHA-256 mismatch for $asset (expected $want, got $got): not installing it." }
    Write-Ok "SHA-256 verified: $asset"
    Test-Signature $zip $asset $tag
    $unpacked = Join-Path $tmp "unpacked"
    Expand-Archive -LiteralPath $zip -DestinationPath $unpacked -Force
    $found = Get-ChildItem -LiteralPath $unpacked -Recurse -Depth 1 -Filter "ftx.exe" | Select-Object -First 1
    if (-not $found) { throw "No ftx.exe in $asset." }
    $built = $found.DirectoryName
    if (-not (Test-Build $built $tmp)) { throw "The $tag build does not run on this PC. Build from source with cargo (see README)." }

    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    foreach ($name in @("ftx.exe", "ftx-materials.exe")) {
      $staged = Join-Path $Dest ".$name.new"
      Copy-Item -LiteralPath (Join-Path $built $name) -Destination $staged -Force
      Move-Item -LiteralPath $staged -Destination (Join-Path $Dest $name) -Force
    }
    $new = Get-Installed $exe
    Write-Ok "installed $new -> $exe"
    if ($current -and $current -ne $new) { Write-Step "replaced: $current" }

    if (-not $NoPathUpdate) {
      # Read and write the registry value unexpanded and as REG_EXPAND_SZ, so %VAR% entries survive;
      # [Environment]::SetEnvironmentVariable would store it expanded, as REG_SZ.
      $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Environment")
      try {
        $userPath = [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if (-not (($userPath -split ";") -contains $Dest)) {
          $key.SetValue("Path", ($userPath.TrimEnd(";") + ";" + $Dest).TrimStart(";"), [Microsoft.Win32.RegistryValueKind]::ExpandString)
          # Setting a user variable through .NET broadcasts WM_SETTINGCHANGE, so new terminals see the PATH.
          [Environment]::SetEnvironmentVariable("FTX_INSTALL_PATH_UPDATE", "1", "User")
          [Environment]::SetEnvironmentVariable("FTX_INSTALL_PATH_UPDATE", $null, "User")
          Write-Ok "added $Dest to your user PATH (new terminals see it)"
        }
      } finally { $key.Close() }
      if (-not (($env:Path -split ";") -contains $Dest)) { $env:Path = "$env:Path;$Dest" }
    }
    if ($BodyModel) { $modelOk = Install-Model $tmp }
    else { Write-Step "no body model requested: flat rounds, drafts, exports and tracing work; for drapes rerun with -BodyModel" }
    Write-Step "uninstall: delete $Dest (and the body model under $(Join-Path (Get-HomeDir) '.cache\franken_textiles'))"
    if ($modelOk) { return 0 } else { return 4 }
  } finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
  }
}

# Run with -File these preferences are the script's own; through `irm | iex` they would otherwise stay set in
# the caller's session.
$savedPreferences = $ErrorActionPreference, $ProgressPreference
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # Windows PowerShell 5.1 downloads crawl while drawing progress
try { $code = Invoke-Main } finally { $ErrorActionPreference, $ProgressPreference = $savedPreferences }
# Exit only when this file is the script being run. Through `irm | iex` the code has no file (and
# $PSCommandPath would name the caller's script, which `exit` would end): set LASTEXITCODE instead.
if (${function:Invoke-Main}.File) { exit $code } else { $global:LASTEXITCODE = $code }
