param(
    [string] $Binary = (Join-Path $PSScriptRoot '../target/release/fileport.exe'),
    [ValidateRange(50, 20000)] [int] $FixtureCount = 2000,
    [string] $ScreenshotPath,
    [string] $AttachScreenshotPath,
    [string] $SettingsScreenshotPath,
    [switch] $Baseline,
    [switch] $Previous
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class QuickAttachTest
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
    public static IntPtr FindPicker(bool legacy) { return FindWindow(legacy ? "QuickAttach.Popup" : "Fileport.Popup", null); }
    public static bool CopyNoticeVisible(string label) {
        IntPtr notice = FindWindow("Fileport.CopyNotice", label);
        return notice != IntPtr.Zero && IsWindowVisible(notice);
    }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern bool BringWindowToTop(IntPtr window);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, IntPtr process);
    [DllImport("user32.dll")] private static extern bool AttachThreadInput(uint first, uint second, bool attach);
    [DllImport("kernel32.dll")] private static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr window, int id);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool PostMessage(IntPtr window, int msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")] public static extern IntPtr Read(IntPtr window, int msg, IntPtr wp, StringBuilder lp, int flags, int timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")] public static extern IntPtr Send(IntPtr window, int msg, IntPtr wp, IntPtr lp, int flags, int timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")] public static extern IntPtr Write(IntPtr window, int msg, IntPtr wp, string lp, int flags, int timeout, out IntPtr result);
    [DllImport("user32.dll", SetLastError = true)] private static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll", SetLastError = true)] private static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] private static extern bool UnregisterHotKey(IntPtr window, int id);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct Input { public uint Type; public Payload Data; }
    [StructLayout(LayoutKind.Explicit)] private struct Payload
    {
        [FieldOffset(0)] public Keyboard Keyboard;
        [FieldOffset(0)] public Mouse Mouse;
    }
    [StructLayout(LayoutKind.Sequential)] private struct Keyboard { public ushort Key, Scan; public uint Flags, Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] private struct Mouse { public int X, Y; public uint Data, Flags, Time; public UIntPtr Extra; }
    public static int BringUp(int key)
    {
        ushort[] keys = { 0x11, 0x12, (ushort)key, (ushort)key, 0x12, 0x11 };
        var events = new Input[keys.Length];
        for (int i = 0; i < keys.Length; i++)
            events[i] = new Input { Type = 1, Data = new Payload { Keyboard = new Keyboard { Key = keys[i], Flags = i >= 3 ? 2U : 0U } } };
        uint sent = SendInput((uint)events.Length, events, Marshal.SizeOf(typeof(Input)));
        return sent == events.Length ? 0 : Marshal.GetLastWin32Error();
    }
    public static bool ShortcutOccupied(uint key)
    {
        if (!RegisterHotKey(IntPtr.Zero, 0x3340, 3, key))
            return Marshal.GetLastWin32Error() == 1409;
        UnregisterHotKey(IntPtr.Zero, 0x3340);
        return false;
    }
    public static bool Keypress(ushort key)
    {
        var events = new[] {
            new Input { Type = 1, Data = new Payload { Keyboard = new Keyboard { Key = key } } },
            new Input { Type = 1, Data = new Payload { Keyboard = new Keyboard { Key = key, Flags = 2 } } },
        };
        return SendInput((uint)events.Length, events, Marshal.SizeOf(typeof(Input))) == events.Length;
    }
    public static bool FocusFixture(IntPtr window)
    {
        if (GetForegroundWindow() == window) return true;
        uint caller = GetCurrentThreadId();
        uint foreground = GetWindowThreadProcessId(GetForegroundWindow(), IntPtr.Zero);
        bool joined = foreground != 0 && foreground != caller && AttachThreadInput(caller, foreground, true);
        try {
            BringWindowToTop(window);
            SetForegroundWindow(window);
            return GetForegroundWindow() == window;
        } finally {
            if (joined) AttachThreadInput(caller, foreground, false);
        }
    }
}
'@

function Invoke-Control([IntPtr] $Window, [int] $Message, [int] $W = 0, [int] $L = 0) {
    $answer = [IntPtr]::Zero
    $ok = [QuickAttachTest]::Send($Window, $Message, [IntPtr]$W, [IntPtr]$L, 2, 120, [ref]$answer)
    if ($ok -eq [IntPtr]::Zero) { return -1 }
    return $answer.ToInt32()
}

function Get-Row([IntPtr] $List, [int] $Index) {
    if ((Invoke-Control $List 0x018B) -le $Index) { return '' }
    $buffer = New-Object System.Text.StringBuilder 512
    $answer = [IntPtr]::Zero
    $ok = [QuickAttachTest]::Read($List, 0x0189, [IntPtr]$Index, $buffer, 2, 120, [ref]$answer)
    if ($ok -eq [IntPtr]::Zero) { return '' }
    return $buffer.ToString()
}

function Wait-Until([scriptblock] $Check, [string] $Problem, [int] $Timeout = 7000) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $result = & $Check
        if ($result) { return $result }
        [Threading.Thread]::Sleep(5)
    } while ($clock.ElapsedMilliseconds -lt $Timeout)
    throw $Problem
}

function Save-PickerImage([IntPtr] $Window, [string] $Path) {
    $rect = [QuickAttachTest+Rect]::new()
    $oldDpi = [QuickAttachTest]::SetThreadDpiAwarenessContext([IntPtr](-4))
    try {
        [void][QuickAttachTest]::GetWindowRect($Window, [ref]$rect)
    } finally {
        if ($oldDpi -ne [IntPtr]::Zero) {
            [void][QuickAttachTest]::SetThreadDpiAwarenessContext($oldDpi)
        }
    }
    $bitmap = [Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $drawing = [Drawing.Graphics]::FromImage($bitmap)
    $dc = $drawing.GetHdc()
    try {
        if (-not [QuickAttachTest]::PrintWindow($Window, $dc, 2)) {
            throw 'Could not capture the picker window.'
        }
    } finally {
        $drawing.ReleaseHdc($dc)
        $drawing.Dispose()
    }
    try { $bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Png) } finally { $bitmap.Dispose() }
}

$binaryPath = (Resolve-Path -LiteralPath $Binary).Path
if ((Get-Process -Id $PID).SessionId -eq 0) { throw 'Run this test in an interactive Windows session.' }
if ([QuickAttachTest]::FindPicker($false) -ne [IntPtr]::Zero -or [QuickAttachTest]::FindPicker($true) -ne [IntPtr]::Zero) {
    throw 'Quit Fileport and Quick Attach before running the isolated test.'
}
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('quick-attach-test-' + [Guid]::NewGuid().ToString('N'))
$files = Join-Path $scratch 'fixture'
$images = Join-Path $files 'Screenshots'
[void][IO.Directory]::CreateDirectory($images)
$hostExe = Join-Path $scratch 'DialogFixture.exe'
$output = Join-Path $scratch 'selected.txt'
$profile = Join-Path $scratch 'profile'
$app = $null
$fixture = $null
try {
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    & $compiler /nologo /target:winexe /r:System.Windows.Forms.dll ('/out:' + $hostExe) (Join-Path $PSScriptRoot 'DialogFixture.cs')
    if ($LASTEXITCODE -ne 0) { throw 'Could not build the dialog fixture.' }

    for ($i = 0; $i -lt $FixtureCount; $i++) {
        [IO.File]::WriteAllText((Join-Path $files ('test-{0:00000}.txt' -f $i)), 'Fixture')
    }
    $png = Join-Path $images 'Testing screenshot.png'
    $image = [Drawing.Bitmap]::new(320, 200)
    $brush = [Drawing.Graphics]::FromImage($image)
    try {
        $brush.Clear([Drawing.Color]::MidnightBlue)
        $brush.FillRectangle([Drawing.Brushes]::LightSkyBlue, 30, 30, 260, 50)
        $brush.FillRectangle([Drawing.Brushes]::WhiteSmoke, 30, 105, 180, 66)
        $image.Save($png, [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $brush.Dispose()
        $image.Dispose()
    }
    $pdf = Join-Path $files 'Example invoice.pdf'
    [IO.File]::WriteAllText($pdf, 'Fixture')

    $start = [Diagnostics.Stopwatch]::StartNew()
    $launch = @{
        FilePath = $binaryPath
        ArgumentList = ('--tray --folder "{0}"' -f $files)
        WindowStyle = 'Hidden'
        PassThru = $true
        Environment = @{ FILEPORT_PROFILE = $profile }
    }
    $app = Start-Process @launch
    $window = Wait-Until {
        $found = [QuickAttachTest]::FindPicker($Baseline.IsPresent)
        if ($found -ne [IntPtr]::Zero -and [QuickAttachTest]::GetDlgItem($found, 101) -ne [IntPtr]::Zero) { $found }
    } 'Quick Attach did not initialize.'
    $list = [QuickAttachTest]::GetDlgItem($window, 101)
    [void][QuickAttachTest]::PostMessage($window, 0x8004, [IntPtr]::Zero, [IntPtr]::Zero)
    try {
        Wait-Until { (Invoke-Control $list 0x018B) -gt 0 } 'Initial scan did not populate the picker.' | Out-Null
    } catch {
        $app.Refresh()
        throw ('Initial scan did not populate the picker. Exited={0}, visible={1}, rows={2}, exit code={3}' -f
            $app.HasExited, [QuickAttachTest]::IsWindowVisible($window), (Invoke-Control $list 0x018B), $app.ExitCode)
    }
    $coldMs = $start.ElapsedMilliseconds
    $expected = [IO.Path]::GetFileName($pdf)
    if ((Get-Row $list 0) -ne $expected) { throw 'The initial list was not sorted by recency.' }

    $search = [QuickAttachTest]::GetDlgItem($window, 100)
    $response = [IntPtr]::Zero
    [void][QuickAttachTest]::Write($search, 0x000C, [IntPtr]::Zero, 'testing screenshot', 2, 500, [ref]$response)
    Wait-Until { (Invoke-Control $list 0x018B) -eq 1 -and (Get-Row $list 0) -eq 'Testing screenshot.png' } 'Search did not narrow the list.' | Out-Null
    [void][QuickAttachTest]::Write($search, 0x000C, [IntPtr]::Zero, '', 2, 500, [ref]$response)

    if (-not $Baseline) {
        [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, 111)) 0x00F5)
        Wait-Until { (Invoke-Control $list 0x018B) -eq 1 -and (Get-Row $list 0) -eq 'Testing screenshot.png' } 'The Images button did not filter the picker.' | Out-Null
        [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, 110)) 0x00F5)
        Wait-Until { (Invoke-Control $list 0x018B) -gt 1 } 'The All files button did not restore the files.' | Out-Null
    }

    $recent = Join-Path $files 'Watcher arrival.txt'
    [IO.File]::WriteAllText($recent, 'New file')
    Wait-Until { (Get-Row $list 0) -eq 'Watcher arrival.txt' } 'Watcher did not surface the new file.' | Out-Null
    $renamed = Join-Path $files 'Watcher renamed.txt'
    [IO.File]::Move($recent, $renamed)
    Wait-Until { (Get-Row $list 0) -eq 'Watcher renamed.txt' } 'Watcher did not surface the renamed file.' | Out-Null
    [IO.File]::Delete($renamed)
    Wait-Until { (Get-Row $list 0) -eq $expected } 'Watcher did not remove a deleted file.' | Out-Null

    if ($ScreenshotPath) {
        [Threading.Thread]::Sleep(300)
        Save-PickerImage $window $ScreenshotPath
    }
    [void][QuickAttachTest]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    Wait-Until { -not [QuickAttachTest]::IsWindowVisible($window) } 'Picker did not hide while benchmarking.' | Out-Null
    [Threading.Thread]::Sleep(300)
    $app.Refresh()
    $idleWorkingSet = $app.WorkingSet64
    $idlePrivateBytes = $app.PrivateMemorySize64
    $cpuBefore = $app.TotalProcessorTime.TotalMilliseconds
    [Threading.Thread]::Sleep(2000)
    $app.Refresh()
    $idleCpuMs = $app.TotalProcessorTime.TotalMilliseconds - $cpuBefore
    $times = @(
        foreach ($round in 1..50) {
            $timer = [Diagnostics.Stopwatch]::StartNew()
            [void](Invoke-Control $window 0x8004)
            Wait-Until { [QuickAttachTest]::IsWindowVisible($window) -and (Invoke-Control $list 0x018B) -gt 0 } 'Picker did not become visible.' | Out-Null
            $timer.Elapsed.TotalMilliseconds
            [void][QuickAttachTest]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
            Wait-Until { -not [QuickAttachTest]::IsWindowVisible($window) } 'Picker did not dismiss.' | Out-Null
        }
    ) | Sort-Object

    if (-not $Baseline -and -not $Previous) {
        [void](Invoke-Control $window 0x8004)
        $extraTypes = [ordered]@{ '114' = 'Report.docx'; '115' = 'Voice.opus'; '116' = 'Bundle.7z' }
        foreach ($pair in $extraTypes.GetEnumerator()) {
            $sample = Join-Path $files $pair.Value
            [IO.File]::WriteAllText($sample, 'Type fixture')
            try {
                [void][QuickAttachTest]::Write($search, 0x000C, [IntPtr]::Zero, $pair.Value, 2, 500, [ref]$response)
                [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, [int]$pair.Key)) 0x00F5)
                Wait-Until { (Invoke-Control $list 0x018B) -eq 1 -and (Get-Row $list 0) -eq $pair.Value } "The filter did not recognize $($pair.Value)." | Out-Null
            } finally {
                [IO.File]::Delete($sample)
            }
        }
        [void][QuickAttachTest]::Write($search, 0x000C, [IntPtr]::Zero, '', 2, 500, [ref]$response)
        [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, 110)) 0x00F5)
        Wait-Until { (Get-Row $list 0) -eq $expected -and (Get-Row $list 1) -eq 'Testing screenshot.png' } 'The new filters did not restore the original list.' | Out-Null

        $clipboard = [Windows.Forms.Clipboard]::GetDataObject()
        try {
            [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, 103)) 0x00F5)
            Wait-Until { [QuickAttachTest]::CopyNoticeVisible('Copied 1 path') } 'The copy-path confirmation did not appear.' | Out-Null
            if ([Windows.Forms.Clipboard]::GetText() -ne $pdf) { throw 'Copy path placed the wrong text on the clipboard.' }
            [void](Invoke-Control $window 0x8004)
            [void](Invoke-Control $list 0x0185 1 1)
            [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, 102)) 0x00F5)
            Wait-Until { [QuickAttachTest]::CopyNoticeVisible('Copied 2 files') } 'The multi-file copy confirmation did not appear.' | Out-Null
            $copied = @([Windows.Forms.Clipboard]::GetFileDropList())
            if ($copied.Count -ne 2 -or $copied[0] -ne $pdf -or $copied[1] -ne $png) { throw 'The copied file selection was incorrect.' }
            Wait-Until { -not [QuickAttachTest]::CopyNoticeVisible('Copied 2 files') } 'The copy confirmation did not dismiss.' | Out-Null
        } finally {
            if ($null -eq $clipboard) { [Windows.Forms.Clipboard]::Clear() }
            else { [Windows.Forms.Clipboard]::SetDataObject($clipboard, $true, 5, 30) }
        }

        [void](Invoke-Control $window 0x8004)
        [void][QuickAttachTest]::Write($search, 0x000C, [IntPtr]::Zero, 'testing screenshot', 2, 500, [ref]$response)
        Wait-Until { (Get-Row $list 0) -eq 'Testing screenshot.png' } 'Could not select the screenshot for Open folder.' | Out-Null
        $explorer = New-Object -ComObject Shell.Application
        $priorWindows = @($explorer.Windows() | ForEach-Object HWND)
        [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, 107)) 0x00F5)
        $opened = Wait-Until {
            foreach ($item in $explorer.Windows()) {
                if ($item.LocationURL -like 'file:*' -and ([Uri]$item.LocationURL).LocalPath.TrimEnd('\') -eq $images) {
                    $item
                    break
                }
            }
        } 'Open folder did not navigate Explorer to the selected file folder.'
        if ($opened.HWND -notin $priorWindows) { $opened.Quit() }
    }

    $inputVerified = $true
    $shortcutOccupied = [QuickAttachTest]::ShortcutOccupied(0x46) -or [QuickAttachTest]::ShortcutOccupied(0x20)
    if (-not $shortcutOccupied) { throw 'The app did not register a Windows global shortcut.' }
    $testKey = 0x46
    if (-not $Baseline) {
        $testKey = @(0x47, 0x4A, 0x4B) | Where-Object { -not [QuickAttachTest]::ShortcutOccupied($_) } | Select-Object -First 1
        if (-not $testKey) { throw 'No spare global shortcut for the shortcut editor test.' }
        [void][QuickAttachTest]::PostMessage($window, 0x8004, [IntPtr]::Zero, [IntPtr]::Zero)
        Wait-Until { [QuickAttachTest]::IsWindowVisible($window) } 'Could not open Fileport settings.' | Out-Null
        [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($window, 105)) 0x00F5)
        $editor = Wait-Until {
            $found = [QuickAttachTest]::FindWindow('Fileport.Settings', 'Fileport Settings')
            if ($found -ne [IntPtr]::Zero -and [QuickAttachTest]::IsWindowVisible($found)) { $found }
        } 'The Settings window did not open.'
        if ($SettingsScreenshotPath) { Save-PickerImage $editor $SettingsScreenshotPath }
        $open = [QuickAttachTest]::GetDlgItem($editor, 360)
        $choose = [QuickAttachTest]::GetDlgItem($editor, 361)
        [void][QuickAttachTest]::Write($open, 0x000C, [IntPtr]::Zero, ('Ctrl+Alt+' + [char]$testKey), 2, 500, [ref]$response)
        [void][QuickAttachTest]::Write($choose, 0x000C, [IntPtr]::Zero, 'F8', 2, 500, [ref]$response)
        [void](Invoke-Control ([QuickAttachTest]::GetDlgItem($editor, 350)) 0x00F5)
        $shortcuts = Join-Path $profile 'shortcuts.txt'
        Wait-Until { (Test-Path -LiteralPath $shortcuts) -and -not [QuickAttachTest]::IsWindowVisible($editor) } 'The editor did not save and close.' | Out-Null
        if ((Get-Content -LiteralPath $shortcuts -Raw) -notmatch "open=Ctrl\+Alt\+$([char]$testKey)\s+use=F8") {
            throw 'The edited shortcuts were not persisted.'
        }
        if (-not [QuickAttachTest]::ShortcutOccupied($testKey)) { throw 'The replacement global shortcut was not registered.' }
        [void][QuickAttachTest]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
        Wait-Until { -not [QuickAttachTest]::IsWindowVisible($window) } 'The picker did not return to its tray.' | Out-Null
    }
    foreach ($mode in @('images', 'all')) {
        $fixture = Start-Process -FilePath $hostExe -ArgumentList ('"{0}" "{1}" {2}' -f $files, $output, $mode) -WindowStyle Hidden -PassThru
        $dialog = Wait-Until {
            $found = [QuickAttachTest]::FindWindow('#32770', 'Quick Attach Test Picker')
            if ($found -ne [IntPtr]::Zero -and [QuickAttachTest]::IsWindowVisible($found)) { $found }
        } 'Windows common Open dialog did not appear.'
        Wait-Until { [QuickAttachTest]::FocusFixture($dialog) } 'Could not activate the owned test dialog.' 3000 | Out-Null
        $inputError = [QuickAttachTest]::BringUp($testKey)
        try {
            Wait-Until { [QuickAttachTest]::IsWindowVisible($window) } 'Primary shortcut was not available.' 500 | Out-Null
        } catch {
            if (-not $Baseline) { throw 'The edited global shortcut did not open the picker.' }
            $alternateError = [QuickAttachTest]::BringUp(0x20)
            try {
                Wait-Until { [QuickAttachTest]::IsWindowVisible($window) } 'Alternate shortcut was not available.' 500 | Out-Null
            } catch {
                $inputVerified = $false
                Write-Verbose "Windows registered a hotkey, but injected keyboard input did not activate it ($inputError, $alternateError). Testing the hotkey message directly."
                [void][QuickAttachTest]::PostMessage($window, 0x0312, [IntPtr]1, [IntPtr]::Zero)
                Wait-Until { [QuickAttachTest]::IsWindowVisible($window) } 'The window did not respond to the hotkey message.' | Out-Null
            }
        }
        $button = [QuickAttachTest]::GetDlgItem($window, 102)
        $buttonText = New-Object System.Text.StringBuilder 64
        [void][QuickAttachTest]::Read($button, 0x000D, [IntPtr]64, $buttonText, 2, 500, [ref]$response)
        $expectedButton = if ($Baseline) { 'Fill dialog' } else { 'Attach files' }
        if ($buttonText.ToString() -ne $expectedButton) { throw ('Open dialog was not detected. Found ' + $buttonText) }
        if ($mode -eq 'all' -and $AttachScreenshotPath) {
            [Threading.Thread]::Sleep(300)
            Save-PickerImage $window $AttachScreenshotPath
        }

        $expectedRows = if ($mode -eq 'images') { 'Testing screenshot.png' } else { 'Example invoice.pdf' }
        if ((Get-Row $list 0) -ne $expectedRows) { throw ('Incorrect first result for ' + $mode + ': ' + (Get-Row $list 0)) }
        if ($mode -eq 'all') {
            if ((Invoke-Control $list 0x0187 0) -ne 1) { throw 'A new invocation did not select the first result.' }
            [void](Invoke-Control $list 0x0185 1 1)
            if ((Invoke-Control $list 0x0190) -ne 2) { throw 'The fixture could not select both open-dialog results.' }
        }

        if ($Baseline) {
            [void][QuickAttachTest]::PostMessage($window, 0x8007, [IntPtr]102, [IntPtr]::Zero)
        } else {
            Wait-Until { [QuickAttachTest]::FocusFixture($window) } 'Could not focus Fileport for the shortcut test.' 3000 | Out-Null
            if (-not [QuickAttachTest]::Keypress(0x77)) { throw 'Could not send the configured F8 key to Fileport.' }
        }
        Wait-Until { -not [QuickAttachTest]::IsWindowVisible($window) } 'The app did not fill and dismiss.' | Out-Null
        if (-not [QuickAttachTest]::IsWindowVisible($dialog)) { throw 'The Open dialog must stay open for confirmation.' }
        [void][QuickAttachTest]::PostMessage($dialog, 0x0111, [IntPtr]1, [IntPtr]::Zero)
        Wait-Until { Test-Path -LiteralPath $output -PathType Leaf } 'The Open dialog did not accept the selected files.' | Out-Null
        $actual = @([IO.File]::ReadAllLines($output))
        $fixture.WaitForExit(3000) | Out-Null
        [IO.File]::Delete($output)
        $expectedPaths = if ($mode -eq 'images') { @($png) } else { @($pdf, $png) }
        if ((($actual | Sort-Object) -join '|') -ne (($expectedPaths | Sort-Object) -join '|')) {
            $actualNames = $actual | ForEach-Object { [IO.Path]::GetFileName($_) }
            throw ('The {0} dialog opened a different set of fixture files: {1}' -f $mode, ($actualNames -join ', '))
        }
    }

    $app.Refresh()
    $peak = $app.PeakWorkingSet64
    if (-not $Baseline) {
        [void][QuickAttachTest]::PostMessage($window, 0x8007, [IntPtr]205, [IntPtr]::Zero)
        if (-not $app.WaitForExit(5000)) { throw 'Fileport did not quit before testing shortcut persistence.' }
        $app = Start-Process @launch
        Wait-Until {
            $found = [QuickAttachTest]::FindPicker($false)
            if ($found -ne [IntPtr]::Zero -and [QuickAttachTest]::ShortcutOccupied($testKey)) { $found }
        } 'Fileport did not restore the edited shortcut after restarting.' | Out-Null
    }
    [pscustomobject]@{
        result = 'Passed'
        checks = @('initial index', 'search', 'watcher arrival/rename/delete', 'global hotkey registration and handling',
            'image filter ranking', 'one file in native Open dialog', 'two files in native Open dialog',
            'Open requires explicit confirmation') + $(if (-not $Baseline) { @('file type buttons', 'edited global and selection shortcuts', 'settings persist after restart') })
        fixtureFiles = $FixtureCount + 2
        newFeaturesVerified = (-not $Baseline -and -not $Previous)
        keyboardInjectionVerified = $inputVerified
        executableMiB = [Math]::Round((Get-Item -LiteralPath $binaryPath).Length / 1MB, 2)
        coldFirstResultsMs = $coldMs
        warmMedianMs = [Math]::Round(($times[24] + $times[25]) / 2, 1)
        warmP95Ms = [Math]::Round($times[47], 1)
        idleWorkingSetMiB = [Math]::Round($idleWorkingSet / 1MB, 2)
        idlePrivateMiB = [Math]::Round($idlePrivateBytes / 1MB, 2)
        idleCpuMsOverTwoSeconds = $idleCpuMs
        observedPeakWorkingSetMiB = [Math]::Round($peak / 1MB, 2)
    } | ConvertTo-Json
} finally {
    foreach ($process in @($fixture, $app)) {
        if ($process -and -not $process.HasExited) {
            Stop-Process -InputObject $process -ErrorAction SilentlyContinue
            [void]$process.WaitForExit(3000)
        }
    }
    $tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\') + '\'
    $resolved = [IO.Path]::GetFullPath($scratch)
    if ($resolved.StartsWith($tempRoot, [StringComparison]::OrdinalIgnoreCase) -and [IO.Path]::GetFileName($resolved).StartsWith('quick-attach-test-')) {
        Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction SilentlyContinue
    }
}
