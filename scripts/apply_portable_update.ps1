param(
    [Parameter(Mandatory=$true)][int]$WaitPid,
    [Parameter(Mandatory=$true)][string]$StageDir,
    [Parameter(Mandatory=$true)][string]$TargetDir,
    [Parameter(Mandatory=$true)][string]$ZipPath,
    [string]$LogPath,
    [switch]$SkipLaunch
)
$ErrorActionPreference = 'Stop'
if (!$LogPath) {
    $LogPath = Join-Path $PSScriptRoot 'apply_update.log'
}
function Write-UpdateLog([string]$Message) {
    Add-Content -LiteralPath $logPath -Value ("{0} {1}" -f (Get-Date -Format 's'), $Message) -ErrorAction SilentlyContinue
}

# A backup stays on the target volume so a failed copy can be undone by rename.
$journal = [System.Collections.Generic.Stack[object]]::new()
function Install-UpdateDirectory([string]$Source, [string]$Target, [string]$Backup) {
    foreach ($entry in (Get-ChildItem -LiteralPath $Source -Force | Sort-Object Name)) {
        $dest = Join-Path $Target $entry.Name
        $saved = Join-Path $Backup $entry.Name
        if ($Target -eq $TargetDir -and $entry.Name -in @('Data', 'PEeK.exe.old')) {
            throw "Reserved portable path $dest"
        }
        if (($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            ((Test-Path -LiteralPath $dest) -and
             ([IO.File]::GetAttributes($dest) -band [IO.FileAttributes]::ReparsePoint))) {
            throw "Refusing linked update path $dest"
        }
        if ($entry.PSIsContainer) {
            if (![IO.Directory]::Exists($dest)) {
                [IO.Directory]::CreateDirectory($dest) | Out-Null
                $journal.Push(@{ Path = $dest; Directory = $true })
            }
            Install-UpdateDirectory $entry.FullName $dest $saved
            continue
        }
        $exists = [IO.File]::Exists($dest)
        if ([IO.Directory]::Exists($dest)) { throw "Directory in place of file $dest" }
        if ($exists) {
            [IO.Directory]::CreateDirectory($Backup) | Out-Null
            [IO.File]::Move($dest, $saved)
        }
        # Record before copying so even an incomplete file is removed.
        $journal.Push(@{ Path = $dest; Saved = $saved; Existed = $exists })
        [IO.File]::Copy($entry.FullName, $dest, $false)
    }
}

try {
    for ($i = 0; $i -lt 120; $i++) {
        if (!(Get-Process -Id $WaitPid -ErrorAction SilentlyContinue)) { break }
        Start-Sleep -Milliseconds 250
    }
    if (Get-Process -Id $WaitPid -ErrorAction SilentlyContinue) { throw 'Application is still running' }
    $StageDir = (Get-Item -LiteralPath $StageDir).FullName
    $TargetDir = (Get-Item -LiteralPath $TargetDir).FullName
    $zip = Get-Item -LiteralPath $ZipPath
    if ($zip.PSIsContainer -or (Split-Path -Parent $StageDir) -ne $zip.DirectoryName -or
        $StageDir -eq $TargetDir -or $TargetDir.StartsWith($StageDir + '\', [StringComparison]::OrdinalIgnoreCase) -or
        $StageDir.StartsWith($TargetDir + '\', [StringComparison]::OrdinalIgnoreCase) -or
        ([IO.File]::GetAttributes($StageDir) -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Invalid update directories'
    }
    if (![IO.File]::Exists((Join-Path $StageDir 'PEeK.exe'))) { throw 'Missing PEeK.exe' }
    $exePath = Join-Path $TargetDir 'PEeK.exe'
    $backup = Join-Path $TargetDir ('.peek-rollback-' + [guid]::NewGuid().ToString('N'))
    try {
        Install-UpdateDirectory $StageDir $TargetDir $backup
        # Make the previous binary visible to startup cleanup before launching.
        foreach ($change in $journal) {
            if ($change.Path -eq $exePath -and $change.Existed -and
                !(Test-Path -LiteralPath "$exePath.old")) {
                [IO.File]::Move($change.Saved, "$exePath.old")
                $change.Saved = "$exePath.old"
                break
            }
        }
        if (!$SkipLaunch) {
            Start-Process -FilePath $exePath -WorkingDirectory $TargetDir
        }
    } catch {
        $failure = $_
        $incomplete = $false
        while ($journal.Count -gt 0) {
            $change = $journal.Pop()
            try {
                if ($change.Directory) {
                    [IO.Directory]::Delete($change.Path, $false)
                } else {
                    if ([IO.File]::Exists($change.Path)) {
                        [IO.File]::SetAttributes($change.Path, [IO.FileAttributes]::Normal)
                        [IO.File]::Delete($change.Path)
                    }
                    if ($change.Existed) { [IO.File]::Move($change.Saved, $change.Path) }
                }
            } catch {
                $incomplete = $true
                Write-UpdateLog "Rollback failed for $($change.Path). Backup at $backup. $_"
            }
        }
        if (!$incomplete) {
            Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue
            Write-UpdateLog 'Rollback complete.'
        }
        throw $failure
    }
    Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $StageDir -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $ZipPath -Force -ErrorAction SilentlyContinue
    Write-UpdateLog 'Update applied cleanly.'
} catch {
    Write-UpdateLog "Update failed. $_"
    exit 1
}
