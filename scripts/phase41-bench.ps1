$ErrorActionPreference='Stop'
[Threading.Thread]::CurrentThread.CurrentCulture=[Globalization.CultureInfo]::InvariantCulture
$repo=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target=Join-Path $repo 'target'
New-Item -ItemType Directory -Force $target | Out-Null
$fixture=Join-Path $target ('phase41-bench-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $fixture | Out-Null
$marker=Join-Path $fixture '.retrotree-phase41-fixture'
[IO.File]::WriteAllText($marker,$fixture)
try {
    cargo build --locked --release --examples --bin retrotree --manifest-path (Join-Path $repo 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) {throw 'Build failed'}
    $bin=Join-Path $target 'release'
    & (Join-Path $bin 'examples/scan_bench.exe') prepare $fixture
    if ($LASTEXITCODE -ne 0) {throw 'Fixture generation failed'}
    $layout=@(); $frames=@()
    foreach ($count in 1000,10000,100000) {
        $root=Join-Path $fixture "$count"
        $cache=Join-Path $fixture "cache-$count"
        foreach ($iteration in 1..3) {
            $line=& (Join-Path $bin 'examples/ui_bench.exe') $root $cache
            if ($LASTEXITCODE -ne 0) {throw 'Layout benchmark failed'}
            $l=$line | ConvertFrom-Json
            $engine=& (Join-Path $bin 'examples/cache_bench.exe') load $root $cache
            if ($LASTEXITCODE -ne 0) {throw 'Engine benchmark failed'}
            $e=$engine | ConvertFrom-Json
            $layout += [pscustomobject]@{
                files=$count; iteration=$iteration; initial_ms=$l.initial_ms; depth_ms=$l.depth_ms
                navigation_ms=$l.navigation_ms; browse_ms=$l.browse_ms; expand_ms=$l.expand_ms
                flat_ms=$l.flat_ms; flat_expand_ms=$l.flat_expand_ms; flat_blocks=$l.flat_blocks; flat_expanded_blocks=$l.flat_expanded_blocks
                blocks=$l.blocks; depth_blocks=$l.depth_blocks; expanded_blocks=$l.expanded_blocks
                engine_resident_bytes=$l.baseline_bytes; layout_resident_bytes=$l.resident_bytes
                layout_after_bytes=$l.after_bytes; layout_peak_bytes=$l.peak_after_bytes
                engine_peak_bytes=$e.peak_bytes; os_cache='uncontrolled; repeated reads likely warm'
            }
            $output=& (Join-Path $bin 'retrotree.exe') --scan-root $root --cache-dir $cache --ui-smoke
            if ($LASTEXITCODE -ne 0) {throw 'SDL smoke failed'}
            $mem=$output | Where-Object {$_ -match '^UI_MEMORY resident_bytes=(\d+) peak_bytes=(\d+)'} | Select-Object -First 1
            if ($mem -notmatch 'resident_bytes=(\d+) peak_bytes=(\d+)') {throw 'Missing SDL memory'}
            $resident=[long]$Matches[1]; $peak=[long]$Matches[2]
            foreach ($line in $output | Where-Object {$_ -match '^UI_FRAME '}) {
                if ($line -notmatch 'UI_FRAME (\d+)x(\d+) frames=(\d+) mean_ms=([\d.]+) fps=([\d.]+) blocks=(\d+) period_ms=([\d.]+) actual_fps=([\d.]+)') {throw "Invalid frame: $line"}
                $frames += [pscustomobject]@{
                    files=$count; iteration=$iteration; width=$Matches[1]; height=$Matches[2]
                    frames=$Matches[3]; draw_ms=$Matches[4]; draw_fps=$Matches[5]; blocks=$Matches[6]
                    period_ms=$Matches[7]; actual_fps=$Matches[8]
                    resident_bytes=$resident; peak_bytes=$peak; engine_peak_bytes=$e.peak_bytes
                    additional_peak_bytes=([long]$peak-[long]$e.peak_bytes)
                }
            }
        }
    }
    $layout | Export-Csv -NoTypeInformation (Join-Path $repo 'benchmarks/phase41-layout-windows.csv')
    $frames | Export-Csv -NoTypeInformation (Join-Path $repo 'benchmarks/phase41-frame-windows.csv')
    Write-Output 'Phase 4.1 benchmarks complete'
} finally {
    $resolved=(Resolve-Path -LiteralPath $fixture).Path
    if ($resolved -ne $fixture -or (Split-Path $resolved -Parent) -ne $target -or
        -not (Test-Path -LiteralPath $marker) -or [IO.File]::ReadAllText($marker) -ne $fixture -or
        ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Fixture cleanup refused: $fixture"
    }
    [IO.Directory]::Delete($resolved, $true)
}
