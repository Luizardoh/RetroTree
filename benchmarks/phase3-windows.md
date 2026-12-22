# Fase 3 — mediciones Windows

Referencia histórica anterior a la optimización. Datos completos en [phase3-windows.csv](phase3-windows.csv). Las mediciones actuales se reproducen con `./scripts/cache-bench.ps1` y se documentan en [phase3-optimization.md](phase3-optimization.md). Se crean fixtures exclusivos bajo target y se eliminan al terminar. Cada escenario se ejecuta en un proceso release independiente, tres veces por tamaño.

Los fixtures contienen 1.000, 10.000 y 100.000 archivos, nombres largos, 24 niveles y tamaños variados. La generación y el cambio del archivo de prueba quedan fuera del tiempo incremental. La caché del sistema operativo no se controló. Las repeticiones probablemente aprovechan lecturas calientes. No hay medición de arranque frío garantizado.

## Medianas

| Archivos | Escaneo inicial ms | Guardado ms | Carga ms | Caché inicial B | Incremental ms | Diario escrito B | Escaneo rama ms | Escaneo raíz ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1.000 | 423 | 41 | 6,24 | 239.485 | 24,72 | 297 | 2,40 | 600,46 |
| 10.000 | 777 | 67 | 23,41 | 2.334.903 | 27,85 | 297 | 6,39 | 763,74 |
| 100.000 | 11.686 | 373 | 195,15 | 23.289.025 | 86,22 | 297 | 48,57 | 11.522,27 |

El incremental consulta 10, 100 y 1.000 entradas respectivamente. El escaneo de rama consulta las mismas entradas de esa carpeta plana y mide solo escaneo. El incremental incluye identidad, comparación y persistencia. El escaneo de raíz cubre además todas las demás ramas. El coste incremental supera al escaneo de esa rama en este entorno.

| Archivos | RAM pico carga B | RAM pico incremental B | RAM pico escaneo raíz B | Respuesta cancelación ms |
| ---: | ---: | ---: | ---: | ---: |
| 1.000 | 4.812.800 | 4.816.896 | 4.521.984 | 0,10 |
| 10.000 | 11.067.392 | 11.096.064 | 7.376.896 | 0,07 |
| 100.000 | 69.943.296 | 69.865.472 | 28.438.528 | 0,10 |

RAM corresponde al máximo working set del proceso Windows. El pico incremental incluye la carga previa de la caché. La cancelación se solicita tras 2 ms y mide hasta recibir el resultado. Los CSV incluyen estados, capacidades de nodos y nombres, bytes escritos y entradas. No se incluyen escrituras internas del sistema de archivos o de la tarjeta. No se extrapolan estas cifras al RK3326.

Entorno Windows x64, Rust 1.97.1, CMake 4.4.4. La carga de esta versión usaba memoria temporal para validar y decodificar la base. Véase la revisión posterior para las mejoras.
