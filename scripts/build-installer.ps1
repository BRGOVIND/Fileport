param([string] $Compiler)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
if (-not $Compiler) {
    $candidate = Join-Path $root 'target/build-tools/InnoSetup/ISCC.exe'
    if (Test-Path -LiteralPath $candidate -PathType Leaf) {
        $Compiler = $candidate
    } elseif (Get-Command ISCC.exe -ErrorAction SilentlyContinue) {
        $Compiler = (Get-Command ISCC.exe).Source
    } else {
        $Compiler = 'C:/Program Files/Inno Setup 7/ISCC.exe'
    }
}
if (-not (Test-Path -LiteralPath $Compiler -PathType Leaf)) {
    throw 'Install Inno Setup 7 or pass its ISCC.exe path with -Compiler.'
}
$Compiler = (Resolve-Path -LiteralPath $Compiler).Path

Push-Location -LiteralPath $root
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not read the Fileport package version.' }
    $version = ($metadata.packages | Where-Object name -eq 'fileport').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Fileport needs a three-part release version.' }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'The Rust release build failed.' }
    & $Compiler '/Qp' "/DFileportVersion=$version" (Join-Path $root 'installer/Fileport.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup could not compile the installer.' }
    Get-Item -LiteralPath (Join-Path $root "target/package/Fileport-$version-win-x64-Setup.exe")
} finally {
    Pop-Location
}
