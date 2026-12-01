# For a disposable GitHub-hosted x64 Windows VM (or elevated local test with -AllowLocal).
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$InstallerPath,
    [switch]$AllowLocal
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not $AllowLocal) {
    if (-not $IsWindows -or
        $env:GITHUB_ACTIONS -cne 'true' -or
        $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
        $env:RUNNER_OS -cne 'Windows' -or
        $env:RUNNER_ARCH -cne 'X64' -or
        [string]::IsNullOrWhiteSpace($env:RUNNER_TEMP)) {
        throw 'This smoke test runs only on an x64 Windows VM hosted by GitHub Actions (pass -AllowLocal to run locally when elevated).'
    }
}

$resolvedInstaller = (Resolve-Path -LiteralPath $InstallerPath).ProviderPath
$baseTemp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$scratch = Join-Path $baseTemp "Batten-installer-smoke-$([guid]::NewGuid().ToString('N'))"
$installDir = Join-Path $scratch 'App'
$uninstCopyDir = Join-Path $scratch 'UninstallerRun'
$installedExe = Join-Path $installDir 'Batten.exe'
$installedUninst = Join-Path $installDir 'uninstall.exe'
$installRegPath = 'HKLM:\Software\FluentBar'
$uninstRegPath = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\FluentBar'
$shortcutPath = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::CommonPrograms)) 'Batten.lnk'
$legacyShortcut = Join-Path (Split-Path -Parent $shortcutPath) 'FluentBar.lnk'
foreach ($sharedPath in @($installRegPath, $uninstRegPath, $shortcutPath, $legacyShortcut)) {
    if (Test-Path -LiteralPath $sharedPath) {
        throw "The smoke test requires a fresh installation environment. Existing entry: $sharedPath"
    }
}

function Invoke-CliCheck {
    param(
        [string]$Exe,
        [string[]]$Arguments,
        [int]$ExpectedExitCode
    )
    $quoted = ($Arguments | ForEach-Object {
        if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ }
    }) -join ' '
    $psi = [Diagnostics.ProcessStartInfo]::new($Exe, $quoted)
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $p = [Diagnostics.Process]::Start($psi)
    $p.WaitForExit()
    if ($p.ExitCode -ne $ExpectedExitCode) {
        throw "CLI '$Exe $quoted' exited with $($p.ExitCode), expected $ExpectedExitCode"
    }
}

try {
    New-Item -ItemType Directory -Path $scratch -Force | Out-Null

    Write-Host "1. Silent install into $installDir..."
    # /D= must be the final argument without quotes.
    $pInstall = Start-Process -FilePath $resolvedInstaller -ArgumentList '/S', "/D=$installDir" -Wait -PassThru -WindowStyle Hidden
    if ($pInstall.ExitCode -ne 0) {
        throw "Silent install failed with exit code $($pInstall.ExitCode)"
    }

    if (-not (Test-Path -LiteralPath $installedExe -PathType Leaf)) {
        throw "Installed executable missing: $installedExe"
    }
    if (-not (Test-Path -LiteralPath $installedUninst -PathType Leaf)) {
        throw "Installed uninstaller missing: $installedUninst"
    }
    if (-not (Test-Path -LiteralPath $installRegPath)) {
        throw "Install registry key missing: $installRegPath"
    }
    $uninstProps = Get-ItemProperty -LiteralPath $uninstRegPath -ErrorAction Stop
    if ($uninstProps.DisplayName -cne 'Batten' -or -not $uninstProps.DisplayVersion -or -not $uninstProps.InstallLocation -or -not $uninstProps.UninstallString) {
        throw 'Uninstall registry metadata is incomplete.'
    }
    if (-not (Test-Path -LiteralPath $shortcutPath -PathType Leaf)) {
        throw "Start Menu shortcut missing: $shortcutPath"
    }

    Write-Host '2. Verify CLI helper subcommands...'
    $ver = [string]$uninstProps.DisplayVersion
    Invoke-CliCheck -Exe $installedExe -Arguments @('--compare-version', $ver) -ExpectedExitCode 0
    Invoke-CliCheck -Exe $installedExe -Arguments @('--compare-version', '0.0.1') -ExpectedExitCode 1
    Invoke-CliCheck -Exe $installedExe -Arguments @('--compare-version', '99.0.0') -ExpectedExitCode 2
    Invoke-CliCheck -Exe $installedExe -Arguments @('--check-install-dir', $env:ProgramFiles) -ExpectedExitCode 0
    $userTempCheck = Join-Path ([IO.Path]::GetTempPath()) 'Batten'
    Invoke-CliCheck -Exe $installedExe -Arguments @('--check-install-dir', $userTempCheck) -ExpectedExitCode 2

    Write-Host '3. Verify silent in-place upgrade...'
    $pUpgrade = Start-Process -FilePath $resolvedInstaller -ArgumentList '/S', '/UPDATE', "/D=$installDir" -Wait -PassThru -WindowStyle Hidden
    if ($pUpgrade.ExitCode -ne 0) {
        throw "Silent in-place upgrade failed with exit code $($pUpgrade.ExitCode)"
    }
    if (-not (Test-Path -LiteralPath $installedExe -PathType Leaf) -or -not (Test-Path -LiteralPath $uninstRegPath)) {
        throw 'Files or registry missing after in-place upgrade.'
    }
    $otherDir = Join-Path $scratch 'Other'
    $relocation = Start-Process -FilePath $resolvedInstaller -ArgumentList '/S', "/D=$otherDir" -Wait -PassThru -WindowStyle Hidden
    if ($relocation.ExitCode -ne 4 -or (Test-Path -LiteralPath $otherDir) -or
        (Get-ItemPropertyValue -LiteralPath $uninstRegPath -Name InstallLocation) -ine $installDir) {
        throw 'An upgrade with a conflicting install directory changed the existing installation.'
    }

    Write-Host '4. Verify migration of the registered FluentBar installation layout...'
    $legacyExe = Join-Path $installDir 'FluentBar.exe'
    Move-Item -LiteralPath $installedExe -Destination $legacyExe
    Move-Item -LiteralPath $shortcutPath -Destination $legacyShortcut
    Set-ItemProperty -LiteralPath $uninstRegPath -Name DisplayName -Value 'FluentBar'
    $migrated = Start-Process -FilePath $resolvedInstaller -ArgumentList '/S', '/UPDATE' -Wait -PassThru -WindowStyle Hidden
    if ($migrated.ExitCode -ne 0 -or
        (Test-Path -LiteralPath $legacyExe) -or (Test-Path -LiteralPath $legacyShortcut) -or
        -not (Test-Path -LiteralPath $installedExe) -or -not (Test-Path -LiteralPath $shortcutPath) -or
        (Get-ItemPropertyValue -LiteralPath $uninstRegPath -Name DisplayName) -cne 'Batten') {
        throw 'Upgrade did not migrate the installed executable, start-menu shortcut, and display name in place.'
    }

    Write-Host '5. Verify synchronous silent uninstall leaves zero leftovers...'
    New-Item -ItemType Directory -Path $uninstCopyDir -Force | Out-Null
    $uninstCopy = Join-Path $uninstCopyDir 'uninstall.exe'
    Copy-Item -LiteralPath $installedUninst -Destination $uninstCopy -Force
    # Run external copy with _?= as final unquoted argument for synchronous uninstall.
    $pUninstall = Start-Process -FilePath $uninstCopy -ArgumentList '/S', "_?=$installDir" -WorkingDirectory $uninstCopyDir -Wait -PassThru -WindowStyle Hidden
    if ($pUninstall.ExitCode -ne 0) {
        throw "Silent uninstall failed with exit code $($pUninstall.ExitCode)"
    }

    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $hasDir = Test-Path -LiteralPath $installDir
        $hasInstKey = Test-Path -LiteralPath $installRegPath
        $hasUninstKey = Test-Path -LiteralPath $uninstRegPath
        $hasLnk = Test-Path -LiteralPath $shortcutPath
        if (-not $hasDir -and -not $hasInstKey -and -not $hasUninstKey -and -not $hasLnk) {
            Write-Host 'Installer smoke test PASSED (zero leftovers).'
            exit 0
        }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)

    throw "Uninstall left remnants: dir=$hasDir installReg=$hasInstKey uninstReg=$hasUninstKey shortcut=$hasLnk"
} finally {
    if (Test-Path -LiteralPath $scratch) {
        Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
    }
}
