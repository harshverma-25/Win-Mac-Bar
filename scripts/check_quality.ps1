param(
    [Parameter(Position = 0)]
    [string[]]$Checks = @("all")
)

$ErrorActionPreference = "Continue"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$Py = Join-Path $Root ".venv\Scripts\python.exe"
if (-not (Test-Path $Py)) { $Py = "python" }

$Selected = $Checks | ForEach-Object { $_ -split "," } | ForEach-Object { $_.Trim().ToLowerInvariant() } | Where-Object { $_ }
$RunAll = $Selected -contains "all"
$Failed = @()

function Invoke-Step {
    param([string]$Name, [scriptblock]$Action)
    Write-Host "`n=== $Name ===" -ForegroundColor Cyan
    & $Action
    if ($LASTEXITCODE -ne 0) {
        $script:Failed += $Name
        Write-Host "[FAIL] $Name (exit $LASTEXITCODE)" -ForegroundColor Red
    } else {
        Write-Host "[OK] $Name" -ForegroundColor Green
    }
}

if ($RunAll -or $Selected -contains "lint") {
    Invoke-Step "Ruff (lint)" {
        & $Py -m ruff check winbar tests --output-format=concise
    }
}

if ($RunAll -or $Selected -contains "types") {
    Invoke-Step "Pyright (types)" {
        & $Py -m pyright
    }
}

if ($RunAll -or $Selected -contains "complexity") {
    Invoke-Step "Radon (complexity D-F)" {
        & $Py -m radon cc winbar -s -n D -e "build,dist,.venv,assets,__pycache__"
    }
}

if ($RunAll -or $Selected -contains "deadcode") {
    Invoke-Step "Vulture (dead-code candidates, advisory)" {
        & $Py -m vulture winbar --min-confidence 80
        # Advisory only: Qt signals/callbacks/dynamic refs may not be detected.
        $global:LASTEXITCODE = 0
    }
}

if ($RunAll -or $Selected -contains "test") {
    Invoke-Step "Unit tests (offscreen)" {
        $env:QT_QPA_PLATFORM = "offscreen"
        & $Py -B -m unittest discover -s tests -q
    }
}

if ($Failed.Count -gt 0) {
    Write-Host "`nFailed checks: $($Failed -join ', ')" -ForegroundColor Red
    exit 1
}
Write-Host "`nAll requested checks passed." -ForegroundColor Green
exit 0
