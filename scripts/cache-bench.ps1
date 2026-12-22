$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $repo 'target'
New-Item -ItemType Directory -Path $target -Force | Out-Null
$fixture = Join-Path $target ('cache-bench-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $fixture | Out-Null
$marker = Join-Path $fixture '.retrotree-benchmark'
Set-Content -LiteralPath $marker -Value $fixture
try {
    cargo build --release --examples --manifest-path (Join-Path $repo 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    $generator = Join-Path $target 'release/examples/scan_bench.exe'
    $bench = Join-Path $target 'release/examples/cache_bench.exe'
    & $generator prepare $fixture
    if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }
    $rows = @()
    foreach ($count in 1000, 10000, 100000) {
        $root = Join-Path $fixture "$count"
        $file = Get-ChildItem -LiteralPath (Join-Path $root 'group_000') -Filter 'game_00000000_*' | Select-Object -First 1
        if (-not $file) { throw 'Fixture file missing' }
        $originalLength = $file.Length
        foreach ($iteration in 1..3) {
            $stream = [IO.File]::OpenWrite($file.FullName)
            try { $stream.SetLength($originalLength) } finally { $stream.Dispose() }
            $cache = Join-Path $fixture "cache-$count-$iteration"
            foreach ($scenario in 'initial', 'load', 'incremental', 'full_branch', 'full_root', 'cancel') {
                if ($scenario -eq 'incremental') {
                    # The file belongs to this invocation's generated fixture.
                    $stream = [IO.File]::OpenWrite($file.FullName)
                    try { $stream.SetLength(12345) } finally { $stream.Dispose() }
                }
                $line = & $bench $scenario $root $cache
                if ($LASTEXITCODE -ne 0) { throw "Scenario failed: $scenario" }
                $r = $line | ConvertFrom-Json
                $rows += [pscustomobject]@{
                    files = $count; iteration = $iteration; scenario = $scenario; status = $r.status
                    elapsed_ms = ([double]$r.elapsed_ms).ToString('F3', [Globalization.CultureInfo]::InvariantCulture)
                    scan_ms = $r.scan_ms; save_ms = $r.save_ms
                    cancel_ms = ([double]$r.cancel_ms).ToString('F3', [Globalization.CultureInfo]::InvariantCulture)
                    cache_bytes = $r.cache_bytes; written_bytes = $r.written_bytes
                    initial_bytes = $r.initial_bytes; resident_bytes = $r.resident_bytes
                    entries = $r.entries; peak_bytes = $r.peak_bytes; node_bytes = $r.node_bytes; name_bytes = $r.name_bytes
                    os_cache = if ($iteration -eq 1 -and $scenario -eq 'initial') {
                        'uncontrolled after fixture generation'
                    } else {
                        'likely warm after preceding operations; uncontrolled'
                    }
                }
            }
        }
    }
    $output = Join-Path $repo 'benchmarks/phase3-streaming-windows.csv'
    $rows | Export-Csv -NoTypeInformation -LiteralPath $output
    $journalRoot = Join-Path $fixture 'journal-root'
    $journalCache = Join-Path $fixture 'journal-cache'
    New-Item -ItemType Directory -Path $journalRoot | Out-Null
    [IO.File]::WriteAllText((Join-Path $journalRoot '.retrotree-journal-fixture'), $journalRoot)
    for ($i = 0; $i -lt 1000; $i++) {
        [IO.File]::WriteAllBytes((Join-Path $journalRoot ("static_{0:D4}.rom" -f $i)), [byte[]]::new(0))
    }
    $journalRows = foreach ($scenario in 'journal_build', 'journal_load', 'compact', 'journal_compacted') {
        $line = & $bench $scenario $journalRoot $journalCache
        if ($LASTEXITCODE -ne 0) { throw "Journal scenario failed: $scenario" }
        $r = $line | ConvertFrom-Json
        [pscustomobject]@{
            scenario = $r.scenario; status = $r.status
            elapsed_ms = ([double]$r.elapsed_ms).ToString('F3', [Globalization.CultureInfo]::InvariantCulture)
            cache_bytes = $r.cache_bytes; written_bytes = $r.written_bytes
            initial_bytes = $r.initial_bytes; resident_bytes = $r.resident_bytes
            peak_bytes = $r.peak_bytes; node_bytes = $r.node_bytes; name_bytes = $r.name_bytes
        }
    }
    $journalRows | Export-Csv -NoTypeInformation -LiteralPath (Join-Path $repo 'benchmarks/phase3-journal-windows.csv')
    Write-Output "Results: $output"
} finally {
    $resolved = (Resolve-Path -LiteralPath $fixture).Path
    if ($resolved -eq $fixture -and (Split-Path $resolved -Parent) -eq $target -and
        (Test-Path -LiteralPath $marker) -and (Get-Content -Raw -LiteralPath $marker).Trim() -eq $fixture -and
        -not ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    } else { throw "Fixture cleanup refused: $fixture" }
}
