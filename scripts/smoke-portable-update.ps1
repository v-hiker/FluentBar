# For a disposable GitHub-hosted x64 Windows VM. This script has no local mode.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $CandidatePath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not $IsWindows -or
    $env:GITHUB_ACTIONS -cne 'true' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or
    $env:RUNNER_ARCH -cne 'X64' -or
    [string]::IsNullOrWhiteSpace($env:RUNNER_TEMP)) {
    throw 'This smoke test runs only on an x64 Windows VM hosted by GitHub Actions.'
}

function Get-ExecutableVersion([string] $Path) {
    $versionText = [Diagnostics.FileVersionInfo]::GetVersionInfo($Path).FileVersion
    $version = $null
    if (-not [version]::TryParse($versionText, [ref] $version)) {
        throw "Missing or invalid PE FileVersion in $Path"
    }
    return [version]::new($version.Major, $version.Minor, [Math]::Max(0, $version.Build), [Math]::Max(0, $version.Revision))
}

function Get-Sha256([string] $Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Start-FixtureProcess([string] $Executable, [string[]] $LaunchArguments = @()) {
    $startInfo = [Diagnostics.ProcessStartInfo]::new($Executable)
    $startInfo.UseShellExecute = $false
    $startInfo.WorkingDirectory = Split-Path -Parent $Executable
    $startInfo.Environment['APPDATA'] = $fixtureAppData
    foreach ($argument in $LaunchArguments) {
        $startInfo.ArgumentList.Add($argument)
    }
    return [Diagnostics.Process]::Start($startInfo)
}

function Wait-SmokeCondition([string] $Description, [int] $Seconds, [scriptblock] $Check) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (& $Check) {
            return
        }
        Start-Sleep -Milliseconds 200
    } while ($timer.Elapsed.TotalSeconds -lt $Seconds)
    throw "Timed out after $Seconds s waiting for $Description."
}

function Get-ProcessImage([uint32] $OwnerProcessId) {
    try {
        $owner = [Diagnostics.Process]::GetProcessById([int] $OwnerProcessId)
        try {
            return [IO.Path]::GetFullPath($owner.MainModule.FileName)
        } finally {
            $owner.Dispose()
        }
    } catch {
        return $null
    }
}

function Get-NativeBar([object[]] $Windows) {
    foreach ($window in $Windows) {
        if ($window.ClassName -ceq 'Shell_TrayWnd' -and
            $window.Visible -and
            (Get-ProcessImage $window.ProcessId) -ieq $explorerPath) {
            return $window
        }
    }
    return $null
}

function Test-VisibleWindow([object[]] $Windows, [string] $ClassName, [uint32] $OwnerProcessId) {
    foreach ($window in $Windows) {
        if ($window.ClassName -ceq $ClassName -and
            $window.ProcessId -eq $OwnerProcessId -and $window.Visible) {
            return $true
        }
    }
    return $false
}

$baselineVersion = [version] '0.0.1.0'
$baselineDownload = 'https://github.com/v-hiker/FluentBar/releases/download/v0.0.1'
# Independently pinned from the official release's GitHub asset metadata.
$baselineHash = '3ff0188990d10062750eb95858bb41f5dc365154df9f89e5e87c931a3ea72d78'
$compiledCandidate = (Get-Item -LiteralPath $CandidatePath).FullName
$candidateVersion = Get-ExecutableVersion $compiledCandidate
if ($candidateVersion -le $baselineVersion) {
    throw "Candidate PE version $candidateVersion must be newer than $baselineVersion."
}
$candidateHash = Get-Sha256 $compiledCandidate

$runnerTemp = (Get-Item -LiteralPath $env:RUNNER_TEMP).FullName
$fixtureRoot = Join-Path $runnerTemp "FluentBar portable smoke $([guid]::NewGuid().ToString('N'))"
$fixturePrefix = "$fixtureRoot$([IO.Path]::DirectorySeparatorChar)"
$fixtureAppData = Join-Path $fixtureRoot 'App Data'
$installedDir = Join-Path $fixtureRoot 'Installed Copy'
$downloadDir = Join-Path $fixtureRoot 'Downloaded Copy'
$installedExe = Join-Path $installedDir 'FluentBar.exe'
$downloadedExe = Join-Path $downloadDir 'Batten.exe'
$sidecar = Join-Path $installedDir 'FluentBar.exe.sha256'
$configDir = Join-Path $fixtureAppData 'FluentBar'
$explorerPath = Join-Path $env:SystemRoot 'explorer.exe'
$sessionId = [Diagnostics.Process]::GetCurrentProcess().SessionId

# Read window identities and ping the fixture controller with a bounded WM_NULL.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace FluentBarSmoke
{
    public sealed class DesktopWindow
    {
        public IntPtr Handle;
        public string ClassName;
        public uint ProcessId;
        public bool Visible;
    }

    public static class DesktopProbe
    {
        private delegate bool EnumCallback(IntPtr hwnd, IntPtr state);

        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern bool EnumWindows(EnumCallback callback, IntPtr state);

        [DllImport("user32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
        private static extern int GetClassNameW(IntPtr hwnd, StringBuilder name, int capacity);

        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);

        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern bool IsWindowVisible(IntPtr hwnd);

        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern IntPtr SendMessageTimeoutW(
            IntPtr hwnd, uint message, UIntPtr wparam, IntPtr lparam,
            uint flags, uint timeout, out UIntPtr result);

        public static bool FixtureControllerResponds(DesktopWindow window, uint expectedProcessId)
        {
            if (window.ClassName != "FluentBarController") return false;
            GetWindowThreadProcessId(window.Handle, out uint actualProcessId);
            if (actualProcessId == 0 || actualProcessId != expectedProcessId) return false;
            return SendMessageTimeoutW(window.Handle, 0, UIntPtr.Zero, IntPtr.Zero,
                0x0023, 150, out _) != IntPtr.Zero;
        }

        public static DesktopWindow[] Snapshot()
        {
            var windows = new List<DesktopWindow>();
            EnumWindows((hwnd, state) =>
            {
                var name = new StringBuilder(256);
                if (GetClassNameW(hwnd, name, name.Capacity) == 0) return true;
                string cls = name.ToString();
                if (cls != "Shell_TrayWnd" && cls != "FluentBarController" &&
                    cls != "FluentBarOverlay" && cls != "FluentBarSettingsV3") return true;
                GetWindowThreadProcessId(hwnd, out uint processId);
                windows.Add(new DesktopWindow
                {
                    Handle = hwnd,
                    ClassName = cls,
                    ProcessId = processId,
                    Visible = IsWindowVisible(hwnd)
                });
                return true;
            }, IntPtr.Zero);
            return windows.ToArray();
        }
    }
}
'@

$before = [FluentBarSmoke.DesktopProbe]::Snapshot()
if (@($before | Where-Object ClassName -in 'FluentBarController', 'FluentBarOverlay').Count -ne 0) {
    throw 'A FluentBar instance already owns a window on this runner. The fixture did not start.'
}
$nativeBarStartedVisible = $null -ne (Get-NativeBar $before)
if (-not $nativeBarStartedVisible) {
    Write-Host '[portable-update] No visible Explorer taskbar before startup. Checking the controllers, installation and configuration.'
}

foreach ($dir in $installedDir, $downloadDir, $configDir) {
    $null = [IO.Directory]::CreateDirectory($dir)
}
Write-Host "[portable-update] Fixture: $fixtureRoot"
@'
hide_native_taskbar = false
auto_hide = false
fullscreen_avoidance = false
host_third_party_plugins = false
run_as_admin = false
autostart = false
update_auto_check = false
update_show_notes_after = true
'@ | Set-Content -LiteralPath (Join-Path $configDir 'config.toml') -Encoding utf8NoBOM

Invoke-WebRequest -Uri "$baselineDownload/FluentBar.exe" -OutFile $installedExe -TimeoutSec 45 -MaximumRedirection 5
Invoke-WebRequest -Uri "$baselineDownload/FluentBar.exe.sha256" -OutFile $sidecar -TimeoutSec 30 -MaximumRedirection 5
$checksumText = (Get-Content -LiteralPath $sidecar -Raw -Encoding utf8).Trim()
$checksumMatch = [regex]::Match($checksumText, '\A([0-9a-fA-F]{64})[ \t]+\*?FluentBar\.exe\z')
if (-not $checksumMatch.Success -or
    $checksumMatch.Groups[1].Value -ine $baselineHash -or
    (Get-Sha256 $installedExe) -cne $baselineHash -or
    (Get-ExecutableVersion $installedExe) -ne $baselineVersion) {
    throw 'The installed test fixture does not match the official FluentBar v0.0.1 release.'
}
Copy-Item -LiteralPath $compiledCandidate -Destination $downloadedExe
if ((Get-Sha256 $downloadedExe) -cne $candidateHash -or $candidateHash -ceq $baselineHash) {
    throw 'The staged candidate must match the compiled candidate and differ from the baseline.'
}

$oldProcess = $null
$candidateLauncher = $null
$newProcessId = $null
try {
    $oldProcess = Start-FixtureProcess $installedExe @('--keep-native', '--no-elevate-sync', '--background')
    Write-Host "[portable-update] Started v$($baselineVersion.ToString(3)) with PID $($oldProcess.Id)."
    Wait-SmokeCondition 'v0.0.1 controller readiness' 40 {
        if ($oldProcess.HasExited) {
            throw "FluentBar v0.0.1 stopped during startup with exit code $($oldProcess.ExitCode)."
        }
        $windows = [FluentBarSmoke.DesktopProbe]::Snapshot()
        $controllers = @($windows | Where-Object ClassName -ceq 'FluentBarController')
        return ($controllers.Count -eq 1 -and
            $controllers[0].ProcessId -eq $oldProcess.Id -and
            (Get-ProcessImage $oldProcess.Id) -ieq $installedExe -and
            [FluentBarSmoke.DesktopProbe]::FixtureControllerResponds($controllers[0], $oldProcess.Id) -and
            (-not $nativeBarStartedVisible -or (
                (Test-VisibleWindow $windows 'FluentBarOverlay' $oldProcess.Id) -and
                $null -ne (Get-NativeBar $windows))))
    }

    # No launch arguments. This exercises the same startup branch as opening the newer EXE normally.
    $candidateLauncher = Start-FixtureProcess $downloadedExe
    Write-Host "[portable-update] Started v$($candidateVersion.ToString(3)) without arguments with PID $($candidateLauncher.Id)."
    Wait-SmokeCondition 'old process exit and upgraded controller at the installed path' 70 {
        if (-not $oldProcess.HasExited -or -not $candidateLauncher.HasExited) { return $false }
        if ($candidateLauncher.ExitCode -ne 0) {
            throw "Candidate launcher exited with code $($candidateLauncher.ExitCode)."
        }
        $windows = [FluentBarSmoke.DesktopProbe]::Snapshot()
        $controllers = @($windows | Where-Object ClassName -ceq 'FluentBarController')
        if ($controllers.Count -ne 1) { return $false }
        $ownerId = $controllers[0].ProcessId
        return ($ownerId -ne $oldProcess.Id -and $ownerId -ne $candidateLauncher.Id -and
            (Get-ProcessImage $ownerId) -ieq $installedExe -and
            [FluentBarSmoke.DesktopProbe]::FixtureControllerResponds($controllers[0], $ownerId) -and
            (-not $nativeBarStartedVisible -or (
                (Test-VisibleWindow $windows 'FluentBarOverlay' $ownerId) -and
                $null -ne (Get-NativeBar $windows))))
    }

    $after = [FluentBarSmoke.DesktopProbe]::Snapshot()
    $newController = @($after | Where-Object ClassName -ceq 'FluentBarController')
    if ($newController.Count -ne 1) {
        throw 'The upgraded controller was not stable.'
    }
    $newProcessId = $newController[0].ProcessId
    $configAfter = Get-Content -LiteralPath (Join-Path $configDir 'config.toml') -Raw -Encoding utf8
    if ((Get-ProcessImage $newProcessId) -ine $installedExe -or
        (Get-Sha256 $installedExe) -cne $candidateHash -or
        (Get-ExecutableVersion $installedExe) -ne $candidateVersion -or
        (Get-Sha256 $downloadedExe) -cne $candidateHash -or
        $configAfter -notmatch '(?m)^hide_native_taskbar\s*=\s*false\s*$' -or
        (Test-VisibleWindow $after 'FluentBarSettingsV3' $newProcessId)) {
        throw 'The portable update did not install the candidate in place, preserve the download, and start silently.'
    }
    Write-Host "[portable-update] PASS: v$($baselineVersion.ToString(3)) -> v$($candidateVersion.ToString(3)), PID $newProcessId, SHA-256 $candidateHash"
} catch {
    $snapshot = [FluentBarSmoke.DesktopProbe]::Snapshot() | ForEach-Object {
        "$($_.ClassName) PID=$($_.ProcessId) visible=$($_.Visible)"
    }
    Write-Host "[portable-update] Final window state: $($snapshot -join '; ')"
    if (Test-Path -LiteralPath (Join-Path $configDir 'downloaded-update.log')) {
        Get-Content -LiteralPath (Join-Path $configDir 'downloaded-update.log') -Encoding utf8 -Tail 20
    }
    throw
} finally {
    # Never send stop commands to Explorer or processes outside the generated fixture.
    $cleanupFailed = $false
    foreach ($process in @(Get-Process -Name 'FluentBar*', 'Batten*' -ErrorAction SilentlyContinue)) {
        try {
            $image = Get-ProcessImage $process.Id
            if (-not $image -or -not $image.StartsWith($fixturePrefix, [StringComparison]::OrdinalIgnoreCase)) {
                continue
            }
            if ($process.HasExited -or $process.SessionId -ne $sessionId) { continue }
            $process.Kill()
            if (-not $process.WaitForExit(5000)) {
                $cleanupFailed = $true
                Write-Warning "Fixture process $($process.Id) did not exit after cleanup."
            }
        } catch {
            if (-not $process.HasExited) {
                $cleanupFailed = $true
                Write-Warning "Could not stop fixture process $($process.Id): $_"
            }
        } finally {
            $process.Dispose()
        }
    }
    if ($oldProcess) { $oldProcess.Dispose() }
    if ($candidateLauncher) { $candidateLauncher.Dispose() }
    if ($cleanupFailed) {
        throw 'One or more isolated FluentBar fixture processes did not exit cleanly.'
    }
}
