<#
.SYNOPSIS
Builds lucias-zen3.exe: the release build compiled for Ryzen 5000 (Zen 3) processors
(-C target-cpu=znver3), beside lucias.exe in the repository and, with -GameDir, in the game's
folder. The launcher starts it when "Ryzen 5000 Optimized Build" is ticked (Performance tab)
and the processor runs its instructions (AVX2, BMI2, FMA, VAES, VPCLMULQDQ); else the plain one.
ASCII only.

.DESCRIPTION
The frame on such a PC is bound by the processor (the submitting thread), so code scheduled
and vectorised for it may give some frames a second; measure it (scripts\bench.ps1) before
believing it. Built in a target folder of its own (target\zen3), so the plain release build
is not built again. The shader cache is shared: the translator's identity does not depend on
the compiler's flags. Never publish this exe as the default: it stops on processors without
those instructions.

.EXAMPLE
.\scripts\build-zen3.ps1
.\scripts\build-zen3.ps1 -GameDir 'S:\gta\Gta6fordevelopersacces'
#>
param(
    [string]$GameDir = '',
    # Build at idle priority (while the game runs on the same PC).
    [switch]$Idle
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Push-Location $repo
try {
    $env:RUSTFLAGS = '-C target-cpu=znver3'
    $cargoArgs = @('build', '--release', '--locked', '-p', 'lucias', '--target-dir', 'target\zen3')
    $p = Start-Process -FilePath cargo -ArgumentList $cargoArgs -NoNewWindow -PassThru
    $null = $p.Handle
    if ($Idle) { $p.PriorityClass = 'Idle' }
    $p.WaitForExit()
    if ($p.ExitCode -ne 0) { throw "cargo build failed ($($p.ExitCode))" }
    $built = Join-Path $repo 'target\zen3\release\lucias.exe'
    Copy-Item $built (Join-Path $repo 'lucias-zen3.exe') -Force
    Write-Host "Built: $(Join-Path $repo 'lucias-zen3.exe')"
    if ($GameDir) {
        Copy-Item $built (Join-Path $GameDir 'lucias-zen3.exe') -Force
        Write-Host "Copied to: $(Join-Path $GameDir 'lucias-zen3.exe')"
    }
} finally {
    Remove-Item Env:\RUSTFLAGS -ErrorAction SilentlyContinue
    Pop-Location
}
