# Fetches libmpv for Windows (shinchiro's mpv-dev build) and makes the
# mpv.lib import library that MSVC links against. Needs gh, 7z, dumpbin and
# lib.exe on PATH (a Developer PowerShell, or a GitHub Actions Windows runner
# after msvc-dev-cmd). Leaves libmpv-2.dll in .\mpv, and adds it to PATH and to
# the linker search path, for this PowerShell window or the rest of the CI job.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true # a failing gh, 7z or lib stops the script

# mpv.lib is made last: with it, everything is there.
if (-not (Test-Path mpv\mpv.lib)) {
    gh release download --repo shinchiro/mpv-winbuild-cmake --pattern 'mpv-dev-x86_64-2*.7z' --dir mpv-download --clobber
    7z x -y 'mpv-download\*.7z' -ompv | Out-Null
    $dll = Get-ChildItem mpv -Recurse -Filter 'libmpv*.dll' | Select-Object -First 1
    if (-not $dll) { throw 'libmpv DLL not found in the mpv-dev archive' }

    # dumpbin lists exports as "ordinal hint RVA name".
    $names = dumpbin /nologo /exports $dll.FullName |
        Select-String '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\w+)' |
        ForEach-Object { $_.Matches[0].Groups[1].Value }
    if (-not ($names -contains 'mpv_create')) { throw 'mpv_create missing from the DLL exports' }
    Set-Content mpv\mpv.def (@('EXPORTS') + $names)
    Copy-Item $dll.FullName mpv -ErrorAction SilentlyContinue
    lib /nologo /def:mpv\mpv.def "/name:$($dll.Name)" /out:mpv\mpv.lib /machine:x64
}

$dir = (Resolve-Path mpv).Path
if ($env:GITHUB_ENV) {
    "RUSTFLAGS=-L native=$dir" >> $env:GITHUB_ENV
    $dir >> $env:GITHUB_PATH
} else {
    $env:RUSTFLAGS = "-L native=$dir"
    $env:PATH = "$dir;$env:PATH"
}
