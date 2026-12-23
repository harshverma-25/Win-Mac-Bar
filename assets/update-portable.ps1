param([Parameter(Mandatory=$true)][string]$RequestPath)
$ErrorActionPreference = 'Stop'
$jobDirectory = Split-Path -Parent (Resolve-Path -LiteralPath $RequestPath).Path
$statusPath = Join-Path $jobDirectory 'result.txt'
$replaced = $false
$stagedPath = $null
$backupPath = $null
$targetPath = $null
try {
    $request = Get-Content -LiteralPath $RequestPath -Raw | ConvertFrom-Json
    $sourcePath = (Resolve-Path -LiteralPath $request.source).Path
    $targetPath = (Resolve-Path -LiteralPath $request.target).Path
    if ($sourcePath -eq $targetPath -or [IO.Path]::GetExtension($targetPath) -ne '.exe') {
        throw 'Invalid portable update destination.'
    }
    $parentProcess = [Diagnostics.Process]::GetProcessById([int]$request.parent_pid)
    # Acquire a handle now, preventing a reused PID from becoming the wait target.
    $null = $parentProcess.Handle
    $targetDirectory = Split-Path -Parent $targetPath
    $jobId = [Guid]::NewGuid().ToString('N')
    $stagedPath = Join-Path $targetDirectory ('.winbar-update-' + $jobId + '.exe')
    $backupPath = Join-Path $targetDirectory ('.winbar-backup-' + $jobId + '.exe')
    Copy-Item -LiteralPath $sourcePath -Destination $stagedPath
    Set-Content -LiteralPath (Join-Path $jobDirectory 'ready') -Value 'ready'
    if (-not $parentProcess.WaitForExit(120000)) {
        throw 'WinBar did not exit within two minutes; original executable retained.'
    }
    $parentProcess.Dispose()
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        try {
            # Atomic replacement preserves the previous executable for rollback.
            [IO.File]::Replace($stagedPath, $targetPath, $backupPath)
            $replaced = $true
            break
        } catch {
            if ($attempt -eq 39) { throw }
            Start-Sleep -Milliseconds 250
        }
    }
    Start-Process -FilePath $targetPath -WorkingDirectory $targetDirectory -WindowStyle Hidden
    Set-Content -LiteralPath $statusPath -Value ('Update replaced and launch requested. Backup: ' + $backupPath)
} catch {
    $failure = $_.Exception.Message
    if ($replaced -and (Test-Path -LiteralPath $backupPath)) {
        try {
            [IO.File]::Replace($backupPath, $targetPath, ($backupPath + '.failed'))
            Start-Process -FilePath $targetPath -WindowStyle Hidden
            $failure += ' Previous executable restored and launch requested.'
        } catch { $failure += ' Rollback failed: ' + $_.Exception.Message + '. Backup: ' + $backupPath }
    }
    Set-Content -LiteralPath $statusPath -Value ('Update failed: ' + $failure)
    exit 1
} finally {
    # Only the exact staging file created in this invocation is cleaned up.
    if ($stagedPath -and (Test-Path -LiteralPath $stagedPath)) {
        Remove-Item -LiteralPath $stagedPath -Force -ErrorAction SilentlyContinue
    }
}
