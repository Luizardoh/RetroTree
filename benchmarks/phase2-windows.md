# Fase 2 — mediciones Windows x64

Rust 1.97.1, MSVC, build release. Tres iteraciones por tamaño. Cada iteración inicia un proceso nuevo y realiza tres escaneos completos y una cancelación. El sistema operativo conserva su caché de archivos; el primer escaneo de cada proceso no garantiza disco frío. No existe caché persistente de RetroTree en esta fase.

Los fixtures contienen 100 grupos, una rama de 24 niveles, nombres largos y archivos de 0 a 16.384 bytes. Se excluye su creación del tiempo de escaneo. La memoria del proceso es working set muestreado cada 5 ms y puede perder picos breves. Los bytes de nodos y nombres representan capacidades reservadas, sin overhead del asignador ni estructuras temporales.

| Archivos | Inicial, mediana ms | Repetición 1 ms | Repetición 2 ms | Máximo working set observado en escaneos completos |
|---:|---:|---:|---:|---:|
| 1.000 | 168,537 | 163,324 | 199,847 | 4.493.312 B |
| 10.000 | 547,902 | 634,502 | 561,049 | 7.430.144 B |
| 100.000 | 9.684,648 | 9.932,157 | 10.051,623 | 24.522.752 B |

| Archivos | Capacidad nodos | Capacidad nombres | Cancelación mediana |
|---:|---:|---:|---:|
| 1.000 | 180.224 B | 101.506 B | 0,072 ms |
| 10.000 | 1.441.792 B | 1.005.213 B | 0,084 ms |
| 100.000 | 11.534.336 B | 10.042.272 B | 0,086 ms |

La cancelación se solicitó 2 ms después de iniciar cada escaneo. Estas latencias describen cancelación temprana; no representan el peor caso con I/O bloqueado o un índice grande. Las capacidades del índice excluyen los 124 directorios adicionales en el recuento de archivos de la primera columna, aunque los incluyen en bytes.

Para reproducir en Windows con PowerShell 7, ejecutar `./scripts/scan-bench.ps1`. Crea y elimina únicamente fixtures propios en target y escribe el CSV en target/scan-benchmark.csv. Los resultados de investigación anteriores permanecen en RESEARCH.md y miden operaciones diferentes. Linux y ROCKNIX siguen pendientes de pruebas reales.
