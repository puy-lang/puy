# Installs Puy (puy.exe, puy-runtime.exe and puy-stub.exe) from GitHub Releases on Windows:
#
#     irm https://github.com/puy-lang/puy/releases/latest/download/install.ps1 | iex
#
# Environment variables:
#   PUY_VERSION           the version to install (`0.1.0` or `v0.1.0`); the latest by default
#   PUY_INSTALL_DIR       where to put the executables; `$PUY_HOME\bin` by default
#   PUY_HOME              the home of Puy; `%USERPROFILE%\.puy` by default
#   PUY_TOOLCHAIN_MIRROR  where to download from instead of GitHub Releases: a URL or a local
#                         directory laid out as the releases are
#                         (`<mirror>/download/v<version>/<file>` and
#                         `<mirror>/latest/download/<file>`)
#   PUY_ADD_TO_PATH       `1` to add the directory to the user's PATH without asking, `0` not to
#                         (by default the script asks when the directory is not on PATH)
#
# The archive is checked against the SHA-256 in `SHA256SUMS` before anything is installed.
# Running the script again replaces the installed version. Works in Windows PowerShell 5.1 and
# PowerShell 7.

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $Releases = 'https://github.com/puy-lang/puy/releases'

    function Fail([string] $Message) {
        throw "puy-install: error: $Message"
    }

    function Say([string] $Message) {
        Write-Host "puy-install: $Message"
    }

    # The name of the release target for this computer: the architecture of Windows, not of
    # this process. Windows PowerShell 5.1 started from an x64 process on Arm runs as x64 under
    # emulation, and then both .NET and PROCESSOR_ARCHITECTURE say x64. The system's own
    # PROCESSOR_ARCHITECTURE in the registry is not emulated, and every user can read it
    function Get-Target {
        $arch = $null
        try {
            $arch = (Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment' -Name PROCESSOR_ARCHITECTURE).PROCESSOR_ARCHITECTURE
        } catch {
        }
        if (-not $arch) {
            try {
                $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
            } catch {
                $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
            }
        }
        switch ($arch) {
            { $_ -in 'X64', 'AMD64' } { return 'windows-x64' }
            { $_ -in 'Arm64', 'ARM64' } { return 'windows-arm64' }
            default { Fail "no release of Puy for Windows on $arch" }
        }
    }

    # Downloads (or copies, from a local mirror) $From to the file $To
    function Get-File([string] $From, [string] $To) {
        try {
            if ($From -match '^https?://') {
                Invoke-WebRequest -UseBasicParsing -Uri $From -OutFile $To
            } else {
                Copy-Item -LiteralPath ($From -replace '^file://', '') -Destination $To
            }
        } catch {
            Fail "cannot download ${From}: $($_.Exception.Message)"
        }
    }

    # The version in what $Exe prints (`puy 0.3.0 (...)`), or nothing when it cannot tell
    function Get-PuyVersion([string] $Exe, [string[]] $Arguments) {
        if (-not (Test-Path -LiteralPath $Exe)) { return }
        # Windows PowerShell 5.1 makes an error of each line on the redirected standard error
        $ErrorActionPreference = 'SilentlyContinue'
        $toolchain = $env:PUY_TOOLCHAIN
        try {
            $env:PUY_TOOLCHAIN = 'local'
            $line = & $Exe @Arguments 2>$null | Select-Object -First 1
            if ($line -match '^puy (\S+)') { return $Matches[1] }
        } catch {
        } finally {
            $env:PUY_TOOLCHAIN = $toolchain
        }
    }

    # GitHub accepts TLS 1.2 or later only; Windows PowerShell 5.1 may not offer it by default
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $target = Get-Target
    $base = if ($env:PUY_TOOLCHAIN_MIRROR) { $env:PUY_TOOLCHAIN_MIRROR.TrimEnd('/', '\') } else { $Releases }
    $dir = if ($env:PUY_VERSION) { 'download/v' + ($env:PUY_VERSION -replace '^v', '') } else { 'latest/download' }
    $puyHome = if ($env:PUY_HOME) { $env:PUY_HOME } else { Join-Path $env:USERPROFILE '.puy' }
    $bin = if ($env:PUY_INSTALL_DIR) { $env:PUY_INSTALL_DIR } else { Join-Path $puyHome 'bin' }

    $tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('puy-install-' + [System.Guid]::NewGuid())
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        $sums = Join-Path $tmp 'SHA256SUMS'
        Get-File "$base/$dir/SHA256SUMS" $sums
        # A line is `<SHA-256>  puy-<version>-<target>.zip`
        $pattern = '^([0-9a-f]{64})  (puy-(\S+)-' + [regex]::Escape($target) + '\.zip)$'
        $match = Get-Content -LiteralPath $sums | ForEach-Object { [regex]::Match($_, $pattern) } |
            Where-Object { $_.Success } | Select-Object -First 1
        if (-not $match) { Fail "the release has no archive for $target" }
        $want = $match.Groups[1].Value
        $archive = $match.Groups[2].Value
        $version = $match.Groups[3].Value

        Say "downloading Puy $version for $target"
        $zip = Join-Path $tmp $archive
        Get-File "$base/$dir/$archive" $zip
        $got = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
        if ($got -ne $want) { Fail "the SHA-256 of $archive is $got, and SHA256SUMS says $want" }

        $unpacked = Join-Path $tmp 'unpacked'
        Expand-Archive -LiteralPath $zip -DestinationPath $unpacked
        $from = Join-Path $unpacked "puy-$version-$target"
        New-Item -ItemType Directory -Force -Path $bin | Out-Null
        # The version this run replaces; empty when there is none, or it does not run
        $replaced = Get-PuyVersion (Join-Path $bin 'puy.exe') @('--version')
        foreach ($exe in 'puy.exe', 'puy-runtime.exe', 'puy-stub.exe') {
            $source = Join-Path $from $exe
            if (-not (Test-Path -LiteralPath $source)) { Fail "$archive has no $exe" }
            $dest = Join-Path $bin $exe
            # A running executable cannot be overwritten on Windows, but it can be renamed
            if (Test-Path -LiteralPath $dest) {
                $old = "$dest.old"
                Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue
                Move-Item -LiteralPath $dest -Destination $old -Force
                Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue
            }
            Copy-Item -LiteralPath $source -Destination $dest
        }
        Say "installed puy, puy-runtime and puy-stub $version in $bin"
        # Only a version that switches (0.4.0 or later) knows `+local`
        if ($replaced -and $replaced -ne $version -and (Get-PuyVersion (Join-Path $bin 'puy.exe') @('+local', '--version'))) {
            Say "replaced $replaced; a project with a puy.lock still runs the version written there"
            Say 'to move a project to the latest version, run `puy +latest lock` in it'
        }
    } finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $entries = @($userPath -split ';') + @($env:Path -split ';') | Where-Object { $_ } |
        ForEach-Object { $_.TrimEnd('\') }
    if ($entries -notcontains $bin.TrimEnd('\')) {
        $add = $env:PUY_ADD_TO_PATH
        if (-not $add) {
            $answer = Read-Host "puy-install: add $bin to your PATH? [Y/n]"
            $add = if ($answer -match '^(n|no)$') { '0' } else { '1' }
        }
        if ($add -eq '1') {
            $new = if ($userPath) { "$bin;$userPath" } else { $bin }
            [Environment]::SetEnvironmentVariable('Path', $new, 'User')
            $env:Path = "$bin;$env:Path"
            Say "added $bin to your PATH (open a new terminal to use it elsewhere)"
        } else {
            Say "$bin is not on PATH; add it to use puy without the full path"
        }
    }
}
