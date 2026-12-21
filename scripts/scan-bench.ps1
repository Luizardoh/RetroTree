$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $repo 'target'
$fixture = Join-Path $target ("scan-fixture-" + [guid]::NewGuid().ToString('N'))
$marker = Join-Path $fixture '.retrotree-benchmark'
New-Item -ItemType Directory -Path $fixture | Out-Null
Set-Content -LiteralPath $marker -Value $fixture
try {
    cargo build --release --example scan_bench --manifest-path (Join-Path $repo 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'Benchmark build failed' }
    $exe = Join-Path $target 'release/examples/scan_bench.exe'
    & $exe prepare $fixture
    if ($LASTEXITCODE -ne 0) { throw 'Fixture creation failed' }
    $rows = @()
    foreach ($count in 1000, 10000, 100000) {
        for ($iteration = 1; $iteration -le 3; $iteration++) {
            $info = [Diagnostics.ProcessStartInfo]::new($exe)
            $info.UseShellExecute = $false
            $info.CreateNoWindow = $true
            $info.RedirectStandardInput = $true
            $info.RedirectStandardOutput = $true
            $info.ArgumentList.Add('run')
            $info.ArgumentList.Add((Join-Path $fixture "$count"))
            $process = [Diagnostics.Process]::Start($info)
            try {
                foreach ($phase in 'initial', 'repeat_1', 'repeat_2', 'cancel') {
                    $ready = $process.StandardOutput.ReadLine()
                    if ($ready -ne "READY $phase") { throw "Unexpected worker output: $ready" }
                    $process.Refresh()
                    $baseline = $process.WorkingSet64
                    $peak = $baseline
                    $process.StandardInput.WriteLine('go')
                    $process.StandardInput.Flush()
                    $line = $process.StandardOutput.ReadLineAsync()
                    while (-not $line.IsCompleted) {
                        $process.Refresh()
                        try { $peak = [Math]::Max($peak, $process.WorkingSet64) } catch {}
                        Start-Sleep -Milliseconds 5
                    }
                    $result = $line.Result | ConvertFrom-Json
                    $rows += [pscustomobject]@{
                        files = $count; iteration = $iteration; phase = $result.phase
                        status = $result.status
                        elapsed_ms = ([double]$result.elapsed_ms).ToString('F3', [Globalization.CultureInfo]::InvariantCulture)
                        cancel_ms = ([double]$result.cancel_ms).ToString('F3', [Globalization.CultureInfo]::InvariantCulture)
                        entries = $result.entries
                        node_bytes = $result.node_bytes; name_bytes = $result.name_bytes
                        process_baseline_bytes = $baseline; process_peak_sample_bytes = $peak
                    }
                }
                $process.WaitForExit()
                if ($process.ExitCode -ne 0) { throw 'Benchmark worker failed' }
            } finally { $process.Dispose() }
        }
    }
    $output = Join-Path $target 'scan-benchmark.csv'
    $rows | Export-Csv -NoTypeInformation -LiteralPath $output
    $rows | Format-Table
    Write-Output "Results: $output"
} finally {
    # Delete only the unique fixture created by this invocation.
    $resolved = (Resolve-Path -LiteralPath $fixture).Path
    if ($resolved -eq $fixture -and (Split-Path $resolved -Parent) -eq $target -and
        (Test-Path -LiteralPath $marker) -and (Get-Content -Raw -LiteralPath $marker).Trim() -eq $fixture -and
        -not ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    } else { throw "Fixture cleanup refused: $fixture" }
}
