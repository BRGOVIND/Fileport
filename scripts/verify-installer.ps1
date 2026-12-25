param([string] $Installer)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if (-not $Installer) {
    $version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' |
        Select-Object -First 1).Matches[0].Groups[1].Value
    $Installer = Join-Path $root "target/package/Fileport-$version-win-x64-Setup.exe"
}
$setup = (Resolve-Path -LiteralPath $Installer).Path
$key = 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Uninstall/{2C689B35-E0C1-4608-B77D-43444D329091}_is1'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs/Fileport'
$application = Join-Path $installDir 'Fileport.exe'
$startLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'Fileport.lnk'
$startupLink = Join-Path ([Environment]::GetFolderPath('Startup')) 'Fileport.lnk'
foreach ($path in @($key, $installDir, $startLink, $startupLink)) {
    if (Test-Path -LiteralPath $path) {
        throw "Installer verification requires a clean Fileport install. Found $path"
    }
}
if (Get-Process -Name Fileport -ErrorAction SilentlyContinue) {
    throw 'Quit Fileport before testing the installer.'
}
if ((Get-Process -Id $PID).SessionId -eq 0) {
    throw 'Run installer verification in an interactive Windows session.'
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class FileportSetupProbe
{
    private delegate bool EnumChild(IntPtr window, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr FindWindow(string cls, string name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr root, EnumChild callback, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumChild callback, IntPtr data);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wp, IntPtr lp);

    public static bool PickerVisible()
    {
        IntPtr window = FindWindow("Fileport.Popup", null);
        return window != IntPtr.Zero && IsWindowVisible(window);
    }

    public static IntPtr SetupWindow()
    {
        IntPtr wizard = IntPtr.Zero;
        EnumWindows((window, state) => {
            if (!IsWindowVisible(window)) return true;
            var name = new StringBuilder(80);
            GetClassName(window, name, name.Capacity);
            if (name.ToString() != "TWizardForm") return true;
            GetWindowText(window, name, name.Capacity);
            if (!name.ToString().StartsWith("Setup - Fileport", StringComparison.Ordinal)) return true;
            wizard = window;
            return false;
        }, IntPtr.Zero);
        return wizard;
    }

    public static bool ClickSetupButton(string expected)
    {
        IntPtr wizard = SetupWindow();
        if (wizard == IntPtr.Zero) return false;
        IntPtr button = IntPtr.Zero;
        EnumChildWindows(wizard, (window, data) => {
            if (!IsWindowVisible(window) || !IsWindowEnabled(window)) return true;
            var text = new StringBuilder(80);
            GetWindowText(window, text, text.Capacity);
            var label = text.ToString().Replace("&", "").Trim(' ', '>');
            if (!String.Equals(label, expected, StringComparison.OrdinalIgnoreCase)) return true;
            button = window;
            return false;
        }, IntPtr.Zero);
        return button != IntPtr.Zero && PostMessage(button, 0x00F5, IntPtr.Zero, IntPtr.Zero);
    }
}
'@
if ([FileportSetupProbe]::SetupWindow() -ne [IntPtr]::Zero) {
    throw 'Close the existing Fileport setup before running installer verification.'
}

function Wait-Until([scriptblock] $Check, [string] $Failure, [int] $Milliseconds = 12000) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $result = & $Check
        if ($result) { return $result }
        Start-Sleep -Milliseconds 60
    } while ($clock.ElapsedMilliseconds -lt $Milliseconds)
    throw $Failure
}

function Get-InstalledUninstaller {
    if (-not (Test-Path -LiteralPath $key)) { return }
    $entry = Get-ItemProperty -LiteralPath $key
    $uninstall = [string]$entry.UninstallString
    if ($uninstall -match '^"([^"]+)"') {
        $owned = Join-Path $installDir 'unins000.exe'
        if ($matches[1] -eq $owned -and (Test-Path -LiteralPath $owned -PathType Leaf)) {
            return $owned
        }
    }
}

$fixture = Join-Path $root ('target/installer-verification/' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory((Join-Path $fixture 'profile'))
$oldProfile = $env:FILEPORT_PROFILE
$env:FILEPORT_PROFILE = Join-Path $fixture 'profile'
$preferences = Join-Path $env:FILEPORT_PROFILE 'folders.txt'
[IO.File]::WriteAllText($preferences, $fixture)
$shell = New-Object -ComObject WScript.Shell
$wizard = $null

try {
    $installLog = Join-Path $fixture 'first-install.log'
    $wizard = Start-Process -FilePath $setup -ArgumentList ('/LOG="{0}"' -f $installLog) -WindowStyle Hidden -PassThru
    Wait-Until { [FileportSetupProbe]::ClickSetupButton('Next') -or [FileportSetupProbe]::ClickSetupButton('Install') } 'The Fileport Setup options page did not appear.' | Out-Null
    Wait-Until { [FileportSetupProbe]::ClickSetupButton('Finish') } 'Setup did not reach the Finish page.' | Out-Null
    if (-not $wizard.WaitForExit(12000) -or $wizard.ExitCode -ne 0) {
        throw 'The interactive installer did not exit successfully.'
    }
    Wait-Until { [FileportSetupProbe]::PickerVisible() } 'Fileport did not open from the Finish page.' | Out-Null
    if (-not (Test-Path -LiteralPath $application -PathType Leaf)) { throw 'The app is missing from the per-user install directory.' }
    if (-not (Test-Path -LiteralPath $startLink -PathType Leaf)) { throw 'The Start shortcut is missing.' }
    if ($shell.CreateShortcut($startLink).TargetPath -ne $application) { throw 'The Start shortcut points to the wrong file.' }
    if (Test-Path -LiteralPath $startupLink) { throw 'Sign-in startup should be opt-in.' }
    if (-not (Get-InstalledUninstaller)) { throw 'The Apps uninstall registration is missing.' }
    $running = Get-Process -Name Fileport | Where-Object Path -eq $application | Select-Object -First 1
    if (-not $running) { throw 'The installed executable is not running.' }

    $upgradeLog = Join-Path $fixture 'reinstall.log'
    $reinstall = Start-Process -FilePath $setup -ArgumentList ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS="startup" /LOG="{0}"' -f $upgradeLog) -WindowStyle Hidden -Wait -PassThru
    if ($reinstall.ExitCode -ne 0 -or -not $running.WaitForExit(5000)) {
        throw 'Reinstall did not close and replace the running copy.'
    }
    if (-not (Test-Path -LiteralPath $startupLink -PathType Leaf)) { throw 'The optional sign-in shortcut is missing.' }
    $startup = $shell.CreateShortcut($startupLink)
    if ($startup.TargetPath -ne $application -or $startup.Arguments -ne '--tray') {
        throw 'The sign-in shortcut does not launch Fileport in the tray.'
    }
    Start-Process -FilePath $startupLink -WindowStyle Hidden
    Wait-Until { Get-Process -Name Fileport -ErrorAction SilentlyContinue | Where-Object Path -eq $application | Select-Object -First 1 } 'The sign-in shortcut did not start Fileport.' | Out-Null
    if ([FileportSetupProbe]::PickerVisible()) { throw 'The sign-in shortcut opened the picker instead of the tray.' }
    Start-Process -FilePath $startLink -WindowStyle Hidden
    Wait-Until { [FileportSetupProbe]::PickerVisible() } 'The Start shortcut did not reopen the tray instance.' | Out-Null

    $uninstaller = Get-InstalledUninstaller
    $uninstallLog = Join-Path $fixture 'uninstall.log'
    $removed = Start-Process -FilePath $uninstaller -ArgumentList ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG="{0}"' -f $uninstallLog) -WindowStyle Hidden -Wait -PassThru
    if ($removed.ExitCode -ne 0) { throw 'The uninstaller reported a failure.' }
    foreach ($path in @($key, $installDir, $startLink, $startupLink)) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall left an installed item: $path" }
    }
    if ([IO.File]::ReadAllText($preferences) -ne $fixture) { throw 'The isolated preference file was changed or removed.' }

    [pscustomobject]@{
        result = 'Passed'
        checks = @(
            'Interactive current-user setup',
            'Open Fileport from Finish',
            'Start menu shortcut and Installed apps registration',
            'Sign-in startup is opt-in',
            'Reinstall while Fileport is running',
            'Optional startup shortcut opens to the tray',
            'Start shortcut opens an existing tray instance',
            'Uninstall while Fileport is running cleans up install and shortcuts',
            'Preserves preferences'
        )
        logs = $fixture
    } | ConvertTo-Json
} finally {
    if ($wizard -and -not $wizard.HasExited) { $wizard.Kill($true) }
    $ownedUninstaller = Get-InstalledUninstaller
    if ($ownedUninstaller) {
        Start-Process -FilePath $ownedUninstaller -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -WindowStyle Hidden -Wait
    }
    $env:FILEPORT_PROFILE = $oldProfile
}
