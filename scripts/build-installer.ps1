[CmdletBinding()]
param(
    [string]$ExePath = 'target/x86_64-pc-windows-gnu/release/batten.exe',
    [string]$OutputPath = 'dist/Batten-x64-setup.exe',
    [string]$Version = '',
    [string]$MakensisPath = ''
)

$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath

function Resolve-RepoPath {
    param([string]$Path)
    if ([System.IO.Path]::IsPathRooted($Path)) {
        return $Path
    }
    return (Join-Path $repoRoot $Path)
}

function Find-Makensis {
    param([string]$Explicit)
    $candidates = @($Explicit, $env:BATTEN_NSIS, $env:FLUENTBAR_NSIS)
    $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($cmd) {
        $candidates += $cmd.Source
    }
    if (${env:ProgramFiles(x86)}) {
        $candidates += (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe')
    }
    if ($env:ProgramFiles) {
        $candidates += (Join-Path $env:ProgramFiles 'NSIS\makensis.exe')
    }
    if ($env:USERPROFILE) {
        $candidates += (Join-Path $env:USERPROFILE 'scoop\apps\nsis\current\makensis.exe')
    }
    if ($env:SCOOP) {
        $candidates += (Join-Path $env:SCOOP 'apps\nsis\current\makensis.exe')
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).ProviderPath
        }
    }
    return $null
}

$resolvedExe = Resolve-RepoPath -Path $ExePath
if (-not (Test-Path -LiteralPath $resolvedExe -PathType Leaf)) {
    throw "Executable not found: $resolvedExe"
}
$resolvedExe = (Resolve-Path -LiteralPath $resolvedExe).ProviderPath

if (-not $Version) {
    $cargoToml = Get-Content -LiteralPath (Join-Path $repoRoot 'Cargo.toml') -Raw -Encoding utf8
    if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1].Trim()
    } else {
        throw 'Could not parse package version from Cargo.toml'
    }
}
$Version = $Version.TrimStart('v', 'V')
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)$') {
    throw "Unsupported version format '$Version'; expected X.Y.Z"
}
$viVersion = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"
$fileVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($resolvedExe)
if ($fileVersion.ProductName -cne 'Batten' -or $fileVersion.ProductVersion -cne $Version) {
    throw "Expected Batten $Version in $resolvedExe, found '$($fileVersion.ProductName)' '$($fileVersion.ProductVersion)'."
}

$makensis = Find-Makensis -Explicit $MakensisPath
if (-not $makensis) {
    throw 'makensis.exe not found. Run ./scripts/install-nsis.ps1 first or set BATTEN_NSIS.'
}

$nsiScript = Join-Path $repoRoot 'packaging\windows\batten.nsi'
if (-not (Test-Path -LiteralPath $nsiScript -PathType Leaf)) {
    throw "NSIS script missing: $nsiScript"
}

$iconPath = Join-Path $repoRoot 'assets\batten.ico'
if (-not (Test-Path -LiteralPath $iconPath -PathType Leaf)) {
    throw "Icon missing: $iconPath"
}

$resolvedOut = Resolve-RepoPath -Path $OutputPath
$outDir = Split-Path -Parent $resolvedOut
if ($outDir -and -not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}
if ([IO.Path]::GetFullPath($resolvedOut) -ieq $resolvedExe) {
    throw 'The installer and its input executable must use different output paths.'
}

Write-Host "Building Batten installer v$Version using $makensis..."
$stagedOut = Join-Path $outDir ("batten-setup-{0}.tmp" -f [guid]::NewGuid().ToString('N'))
try {
    & $makensis `
        '/V3' '/INPUTCHARSET' 'UTF8' `
        "/DPRODUCT_VERSION=$Version" `
        "/DVI_PRODUCT_VERSION=$viVersion" `
        "/DMAIN_EXE=$resolvedExe" `
        "/DAPP_ICON=$iconPath" `
        "/DOUT_FILE=$stagedOut" `
        $nsiScript
    if ($LASTEXITCODE -ne 0) {
        throw "makensis exited with code $LASTEXITCODE"
    }
    $item = Get-Item -LiteralPath $stagedOut -ErrorAction Stop
    if ($item.Length -lt 262144) {
        throw "Built installer is unexpectedly small ($($item.Length) bytes): $stagedOut"
    }
    Move-Item -LiteralPath $stagedOut -Destination $resolvedOut -Force
} finally {
    if (Test-Path -LiteralPath $stagedOut) { Remove-Item -LiteralPath $stagedOut -Force }
}
$item = Get-Item -LiteralPath $resolvedOut
$hash = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host "Built installer: $($item.FullName) ($($item.Length) bytes, SHA-256: $hash)"
