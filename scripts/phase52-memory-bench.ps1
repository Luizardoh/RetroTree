$ErrorActionPreference = 'Stop'
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $repo 'target'
$fixture = Join-Path $target ('phase52-memory-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $fixture | Out-Null
$marker = Join-Path $fixture '.retrotree-phase52-fixture'
[IO.File]::WriteAllText($marker, $fixture)
try {
    cargo build --release --examples --manifest-path (Join-Path $repo 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'Release benchmark build failed' }
    $bin = Join-Path $target 'release/examples'
    & (Join-Path $bin 'scan_bench.exe') prepare $fixture
    if ($LASTEXITCODE -ne 0) { throw 'Fixture preparation failed' }
    $rows = @()
    foreach ($count in 1000, 10000, 100000) {
        foreach ($iteration in 1..3) {
            $root = Join-Path $fixture "$count"
            $cache = Join-Path $fixture "cache-$count-$iteration"
            $data = (& (Join-Path $bin 'ui_bench.exe') $root $cache | ConvertFrom-Json)
            if ($LASTEXITCODE -ne 0) { throw "Benchmark failed for $count" }
            $rows += [pscustomobject]@{
                entries = $count
                iteration = $iteration
                index_bytes_estimate = $data.index_bytes_estimate
                cow_copy_bytes_estimate = $data.cow_copy_bytes_estimate
                baseline_bytes = $data.baseline_bytes
                resident_bytes = $data.resident_bytes
                peak_bytes = $data.peak_after_bytes
                additional_peak_bytes = [long]$data.peak_after_bytes - [long]$data.baseline_bytes
                note = 'Arc snapshot shares index; one COW copy estimated on first concurrent mutation'
            }
        }
    }
    $out = Join-Path $repo 'benchmarks/phase52-memory-windows.csv'
    $rows | Export-Csv -NoTypeInformation -Path $out
    Write-Output "Wrote $out"
} finally {
    $resolved = (Resolve-Path -LiteralPath $fixture).Path
    if ($resolved -ne $fixture -or (Split-Path $resolved -Parent) -ne $target -or
        -not (Test-Path -LiteralPath $marker) -or [IO.File]::ReadAllText($marker) -ne $fixture -or
        ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Fixture cleanup refused: $fixture"
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
