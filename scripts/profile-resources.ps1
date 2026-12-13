param(
    [int]$DurationSeconds = 15,
    [double]$MaxRamMb = 500.0,
    [double]$MaxCpuPct = 5.0,
    [switch]$LaunchDesktop
)

$ErrorActionPreference = "SilentlyContinue"
$logicalCores = [Environment]::ProcessorCount
if ($logicalCores -lt 1) { $logicalCores = 1 }

$spawned = $null
if ($LaunchDesktop) {
    $exe = Join-Path (Get-Location) "target\debug\darkhorse-desktop.exe"
    if (Test-Path $exe) {
        $spawned = Start-Process -FilePath $exe -PassThru
        Start-Sleep -Seconds 3
    } else {
        Write-Error "Desktop binary not found at $exe. Build with: cargo build -p agent-desktop"
        exit 2
    }
}

function Get-DescendantPids([int[]]$RootPids, $AllWmi) {
    $set = New-Object System.Collections.Generic.HashSet[int]
    $queue = New-Object System.Collections.Generic.Queue[int]
    foreach ($p in $RootPids) {
        if ($set.Add($p)) { $queue.Enqueue($p) }
    }
    while ($queue.Count -gt 0) {
        $cur = $queue.Dequeue()
        foreach ($proc in $AllWmi) {
            if ([int]$proc.ParentProcessId -eq $cur) {
                $cid = [int]$proc.ProcessId
                if ($set.Add($cid)) { $queue.Enqueue($cid) }
            }
        }
    }
    return $set
}

$samples = @()
$prevCpu = @{}
$prevTime = [DateTime]::UtcNow

for ($i = 0; $i -lt $DurationSeconds; $i++) {
    Start-Sleep -Seconds 1
    $now = [DateTime]::UtcNow
    $dtSec = ($now - $prevTime).TotalSeconds
    if ($dtSec -le 0) { $dtSec = 1.0 }
    $prevTime = $now

    $allProcs = Get-Process
    $wmi = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name

    $desktopRoots = @($allProcs | Where-Object { $_.ProcessName -in @("darkhorse-desktop", "agent-desktop") } | Select-Object -ExpandProperty Id)
    $harnessRoots = @($allProcs | Where-Object { $_.ProcessName -in @("darkhorse", "agent-harness") } | Select-Object -ExpandProperty Id)
    $workerRoots = @($allProcs | Where-Object { $_.ProcessName -in @("freebuff", "bun", "node") } | Select-Object -ExpandProperty Id)

    $desktopTree = Get-DescendantPids $desktopRoots $wmi
    $dhRamBytes = 0L
    $dhCpuPct = 0.0
    $webviewRamBytes = 0L
    $workerRamBytes = 0L
    $nextCpu = @{}

    foreach ($p in $allProcs) {
        $pidVal = $p.Id
        $cpuSec = 0.0
        try { $cpuSec = $p.CPU } catch { $cpuSec = 0.0 }
        $nextCpu[$pidVal] = $cpuSec

        $isWebView = ($p.ProcessName -like "msedgewebview2*") -and $desktopTree.Contains($pidVal)
        $isDarkHorse = $desktopRoots -contains $pidVal -or $harnessRoots -contains $pidVal -or $isWebView
        $isWorker = ($workerRoots -contains $pidVal) -and $desktopTree.Contains($pidVal)

        if ($isDarkHorse) {
            $dhRamBytes += $p.WorkingSet64
            if ($isWebView) { $webviewRamBytes += $p.WorkingSet64 }
            if ($prevCpu.ContainsKey($pidVal)) {
                $dCpu = [Math]::Max(0.0, $cpuSec - $prevCpu[$pidVal])
                $dhCpuPct += ($dCpu / ($dtSec * $logicalCores)) * 100.0
            }
        } elseif ($isWorker) {
            $workerRamBytes += $p.WorkingSet64
        }
    }
    $prevCpu = $nextCpu

    $samples += [PSCustomObject]@{
        Second       = $i + 1
        DarkHorseMb  = [Math]::Round($dhRamBytes / 1MB, 2)
        WebViewMb    = [Math]::Round($webviewRamBytes / 1MB, 2)
        WorkerMb     = [Math]::Round($workerRamBytes / 1MB, 2)
        DarkHorseCpu = [Math]::Round($dhCpuPct, 2)
    }
}

if ($spawned -and -not $spawned.HasExited) {
    Stop-Process -Id $spawned.Id -Force
}

$ramStats = $samples | Measure-Object -Property DarkHorseMb -Minimum -Average -Maximum
$wvStats  = $samples | Measure-Object -Property WebViewMb -Minimum -Average -Maximum
$wkStats  = $samples | Measure-Object -Property WorkerMb -Minimum -Average -Maximum
$cpuStats = $samples | Measure-Object -Property DarkHorseCpu -Minimum -Average -Maximum

Write-Output ""
Write-Output "=== DarkHorse Resource Profile ($DurationSeconds s, $logicalCores logical cores) ==="
Write-Output ("{0,-24} {1,10} {2,10} {3,10}" -f "Metric", "Min", "Avg", "Peak")
Write-Output ("{0,-24} {1,10:N2} {2,10:N2} {3,10:N2}" -f "DarkHorse RAM (MB)", $ramStats.Minimum, $ramStats.Average, $ramStats.Maximum)
Write-Output ("{0,-24} {1,10:N2} {2,10:N2} {3,10:N2}" -f "  WebView2 RAM (MB)", $wvStats.Minimum, $wvStats.Average, $wvStats.Maximum)
Write-Output ("{0,-24} {1,10:N2} {2,10:N2} {3,10:N2}" -f "External Worker (MB)", $wkStats.Minimum, $wkStats.Average, $wkStats.Maximum)
Write-Output ("{0,-24} {1,10:N2} {2,10:N2} {3,10:N2}" -f "DarkHorse CPU (%)", $cpuStats.Minimum, $cpuStats.Average, $cpuStats.Maximum)
Write-Output ""

$failed = $false
if ($ramStats.Maximum -gt $MaxRamMb) {
    Write-Error ("FAIL: Peak DarkHorse RAM {0:N2} MB exceeds budget {1:N2} MB" -f $ramStats.Maximum, $MaxRamMb)
    $failed = $true
}
if ($cpuStats.Average -gt $MaxCpuPct) {
    Write-Error ("FAIL: Avg DarkHorse CPU {0:N2}% exceeds budget {1:N2}%" -f $cpuStats.Average, $MaxCpuPct)
    $failed = $true
}
if ($failed) { exit 1 }
Write-Output ("PASS: RAM peak {0:N2} MB <= {1:N2} MB, CPU avg {2:N2}% <= {3:N2}%" -f $ramStats.Maximum, $MaxRamMb, $cpuStats.Average, $MaxCpuPct)
exit 0
