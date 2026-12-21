param([ValidateRange(1, 1000000)][int]$Files = 10000)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $repo 'target'
if (-not (Test-Path -LiteralPath $target)) { New-Item -ItemType Directory -Path $target | Out-Null }
$root = Join-Path $target ("scan-demo-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
Set-Content -LiteralPath (Join-Path $root '.retrotree-demo') -Value $root
$groups = @()
foreach ($name in 'PSP', 'GBA', 'PSX', 'ARCADE') {
    $dir = Join-Path $root $name
    New-Item -ItemType Directory -Path $dir | Out-Null
    $groups += $dir
}
for ($i = 0; $i -lt $Files; $i++) {
    $path = Join-Path ($groups[$i % $groups.Count]) ("game_{0:D7}.rom" -f $i)
    $file = [IO.File]::Open($path, [IO.FileMode]::CreateNew)
    try { $file.SetLength(@(0, 512, 4096, 16384, 65536)[$i % 5]) }
    finally { $file.Dispose() }
}
Write-Output $root
