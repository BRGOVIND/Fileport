<p align="center">
  <img src="assets/fileport.png" width="220" alt="Fileport logo">
</p>

<h1 align="center">Fileport</h1>

<p align="center">
  <a href="https://github.com/BRGOVIND/Fileport/releases/download/v0.2.3/Fileport-0.2.3-win-x64-Setup.exe"><strong>Download for Windows (x64)</strong></a>
  · <a href="https://github.com/BRGOVIND/Fileport/releases/latest">Release notes</a>
  · <a href="https://github.com/BRGOVIND/Fileport/issues">Issues and feedback</a>
</p>

**The file you just made, one shortcut away.**

I built Fileport for myself. I’d download a PDF, try to attach it seconds later, and still end up clicking through folders. Now I can bring up my recent files right inside that workflow.

## Quick setup

1. Run Fileport Setup on Windows 10 (1607 or later) or Windows 11, x64. You can choose to have Fileport start when you sign in.
2. Open a Windows **Attach** or **Open** dialog and press **Ctrl+Alt+F**.
3. Pick a recent file and press **Enter**. Fileport fills in the filename, and you click **Open** to confirm.

If Fileport can’t fill a custom file dialog, it copies the path so you can paste it into the filename field. The Windows installer is unsigned.

## What you can do

- **Find the file you just made.** Fileport watches Downloads, Screenshots, and Desktop by default. Search by file or folder name, switch between file-type tabs, or use image thumbnails to spot the right screenshot.
- **Copy or reveal a file.** Open Fileport outside a file dialog to copy a file for pasting. Choose **Copy path** to copy its full path, or **Open folder** to reveal it in Explorer.
- **Customize shortcuts and folders.** In **Settings**, edit **Open Fileport** or another shortcut, then click **Save**. Use **Folders** to add or remove watched locations.

## How it works

Fileport is written in Rust and uses native Win32 controls for the picker, tray icon, and keyboard shortcuts. A background worker uses the `notify` crate to watch your folders and keeps up to 1,200 recent entries in memory. The list is ready when you open Fileport, and thumbnails load in the background as you browse. Inno Setup packages the Windows installer.

To build from source on Windows, install Rust and the Visual Studio C++ build tools, then run:

```powershell
cargo build --release --locked
```

The executable is at `target\release\fileport.exe`.

## Feedback and credits

I’m open to bug reports, ideas for updates, and pull requests. If something feels clunky, tell me what you were trying to do in a [GitHub issue](https://github.com/BRGOVIND/Fileport/issues).

Inspired by [File Picker Teleport](https://github.com/sscoob/file-picker-teleport). [MIT license](LICENSE) · [Michroma font license](assets/Michroma-LICENSE.txt).

## Watch Fileport in action

[![Watch the Fileport demo showing the recent-file picker](assets/fileport-demo.jpg)](https://github.com/BRGOVIND/Fileport/releases/download/v0.2.3/Fileport-launch-v7.mp4)

[Get the 29-second demo (MP4)](https://github.com/BRGOVIND/Fileport/releases/download/v0.2.3/Fileport-launch-v7.mp4)
