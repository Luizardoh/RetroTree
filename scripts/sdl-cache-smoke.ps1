$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $repo 'target'
New-Item -ItemType Directory -Path $target -Force | Out-Null
$fixture = Join-Path $target ('sdl-cache-smoke-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $fixture | Out-Null
$marker = Join-Path $fixture '.retrotree-smoke'
Set-Content -LiteralPath $marker -Value $fixture
try {
    $root = Join-Path $fixture 'root'
    $cache = Join-Path $fixture 'cache'
    New-Item -ItemType Directory -Path $root | Out-Null
    for ($i = 0; $i -lt 10000; $i++) {
        [IO.File]::WriteAllBytes((Join-Path $root ("game_{0:D5}.rom" -f $i)), [byte[]]::new($i % 1024))
    }
    cargo build --manifest-path (Join-Path $repo 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    & (Join-Path $target 'debug/retrotree.exe') --scan-root $root --cache-dir $cache --cache-smoke-test
    if ($LASTEXITCODE -ne 0) { throw 'SDL cache smoke failed' }
} finally {
    $resolved = (Resolve-Path -LiteralPath $fixture).Path
    if ($resolved -eq $fixture -and (Split-Path $resolved -Parent) -eq $target -and
        (Test-Path -LiteralPath $marker) -and (Get-Content -Raw -LiteralPath $marker).Trim() -eq $fixture -and
        -not ((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    } else { throw "Fixture cleanup refused: $fixture" }
}
