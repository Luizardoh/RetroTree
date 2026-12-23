$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = Join-Path $repo 'target'
New-Item -ItemType Directory -Force -Path $target | Out-Null
$base = Join-Path $target ('phase4-demo-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $base | Out-Null
$root = Join-Path $base 'roms'
New-Item -ItemType Directory -Path $root | Out-Null
$groups = @(
    @{ Name='PSP'; Size=800000; Count=8 },
    @{ Name='Dreamcast'; Size=500000; Count=9 },
    @{ Name='PlayStation'; Size=320000; Count=12 },
    @{ Name='Nintendo 64'; Size=125000; Count=15 },
    @{ Name='GBA'; Size=32000; Count=20 },
    @{ Name='Arcade'; Size=12000; Count=35 },
    @{ Name='NES'; Size=4000; Count=25 }
)
foreach ($group in $groups) {
    $folder = Join-Path $root $group.Name
    New-Item -ItemType Directory -Path $folder | Out-Null
    for ($i=0; $i -lt $group.Count; $i++) {
        $name = if ($i -eq 0) { 'Colección principal.rom' } else { 'Juego {0:D2}.rom' -f $i }
        $file = [IO.File]::Open((Join-Path $folder $name),[IO.FileMode]::CreateNew)
        try { $file.SetLength([long]($group.Size / ($i+1))) } finally { $file.Dispose() }
    }
}
[IO.File]::WriteAllBytes((Join-Path $root 'sin tamaño.txt'),[byte[]]::new(0))
Write-Output $base
