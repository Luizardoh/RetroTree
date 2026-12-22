param(
    [Parameter(Mandatory)][string]$LegacyExe,
    [Parameter(Mandatory)][string]$StreamingExe
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $repo 'target'
$fixture = Join-Path $target ('memory-probe-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $fixture | Out-Null
$marker = Join-Path $fixture '.retrotree-probe'
Set-Content -LiteralPath $marker -Value $fixture
try {
    $generator = Join-Path $target 'release/examples/scan_bench.exe'
    & $generator prepare $fixture
    if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }
    $rows = foreach ($count in 1000, 10000, 100000) {
        $root = Join-Path $fixture "$count"
        $cache = Join-Path $fixture "cache-$count"
        & $StreamingExe initial $root $cache | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Cache creation failed' }
        foreach ($iteration in 1..3) {
            foreach ($reader in 'legacy', 'streaming') {
                $exe = if ($reader -eq 'legacy') { $LegacyExe } else { $StreamingExe }
                $line = & $exe load $root $cache
                if ($LASTEXITCODE -ne 0) { throw 'Load failed' }
                $r = $line | ConvertFrom-Json
                [pscustomobject]@{
                    files = $count; iteration = $iteration; reader = $reader
                    elapsed_ms = ([double]$r.elapsed_ms).ToString('F3', [Globalization.CultureInfo]::InvariantCulture)
                    initial_bytes = $r.initial_bytes; resident_bytes = $r.resident_bytes; peak_bytes = $r.peak_bytes
                }
            }
        }
    }
    $rows | Export-Csv -NoTypeInformation -LiteralPath (Join-Path $repo 'benchmarks/phase3-memory-probe-windows.csv')
} finally {
    $resolved = (Resolve-Path -LiteralPath $fixture).Path
    if ($resolved -eq $fixture -and (Split-Path $resolved -Parent) -eq $target -and
        (Test-Path -LiteralPath $marker) -and (Get-Content -Raw -LiteralPath $marker).Trim() -eq $fixture -and
        -not ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    } else { throw "Fixture cleanup refused: $fixture" }
}
