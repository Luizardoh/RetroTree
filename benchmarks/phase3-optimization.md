# Fase 3 — revisión de memoria y diario

Resultados anteriores conservados en [phase3-windows.md](phase3-windows.md) y [CSV original](phase3-windows.csv). Resultados nuevos en [CSV streaming](phase3-streaming-windows.csv) y [CSV diario](phase3-journal-windows.csv). `./scripts/cache-bench.ps1` reproduce las mediciones nuevas en Windows con builds release y fixtures temporales exclusivos.

## Carga

Medianas de tres iteraciones. RAM en bytes de working set del proceso, con una muestra inicial antes de abrir y otra tras completar la carga con el índice vivo. El pico es el máximo del proceso. La medición incluye el entorno de ejecución y páginas compartidas. El valor residente anterior no se instrumentó y queda sin comparar.

| Archivos | Carga anterior ms | Carga nueva ms | Pico anterior B | Pico nuevo B | Inicial nuevo B | Residente nuevo B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1.000 | 6,24 | 4,05 | 4.812.800 | 4.464.640 | 3.678.208 | 4.268.032 |
| 10.000 | 23,41 | 19,19 | 11.067.392 | 7.213.056 | 3.682.304 | 6.508.544 |
| 100.000 | 195,15 | 170,22 | 69.943.296 | 28.991.488 | 3.678.208 | 28.991.488 |

En 100.000 archivos, el pico baja de 66,70 a 27,65 MiB, una reducción aproximada del 58,6 %. El escaneo completo nuevo alcanza 28.430.336 B de pico. El índice sigue necesitando nombres y nodos residentes.

## Comparación residente adicional

El lector histórico no registraba memoria residente. Para medirla se reconstruyó su estrategia de lectura completa, copia de nombres y agregación en una copia aislada. El [parche de referencia](legacy-reader-probe.patch) muestra las diferencias. Se usaron tres procesos independientes por lector y tamaño. Los datos están en [phase3-memory-probe-windows.csv](phase3-memory-probe-windows.csv).

| Archivos | Residente reconstruido B | Residente streaming B | Pico reconstruido B | Pico streaming B |
| ---: | ---: | ---: | ---: | ---: |
| 1.000 | 4.694.016 | 4.259.840 | 4.890.624 | 4.452.352 |
| 10.000 | 7.737.344 | 6.512.640 | 11.149.312 | 7.208.960 |
| 100.000 | 41.201.664 | 29.081.600 | 69.869.568 | 29.081.600 |

En 100.000 archivos la residente reconstruida fue 39,29 MiB y la streaming 27,73 MiB. El proceso empezó alrededor de 3,5 MiB. La reconstrucción aproxima las asignaciones del lector anterior. Su tiempo incluye una comprobación adicional del checksum, por lo que los tiempos históricos de la tabla principal son la referencia para velocidad.

Para repetir esta comparación, copiar `src`, `examples`, `Cargo.toml`, `Cargo.lock` y `.cargo` a una carpeta nueva bajo `target`, aplicar el parche con `git apply --directory=target/NOMBRE benchmarks/legacy-reader-probe.patch` y compilar el ejemplo `cache_bench` en release desde esa copia. Compilar también los ejemplos del proyecto original en release. Ejecutar `./scripts/cache-memory-probe.ps1 -LegacyExe RUTA_EXE_ANTERIOR -StreamingExe RUTA_EXE_ACTUAL`.

## Guardado e incrementales

| Archivos | Guardado anterior ms | Guardado nuevo ms | Incremental anterior ms | Incremental nuevo ms | Escritura incremental B |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1.000 | 41 | 46 | 24,72 | 30,07 | 297 |
| 10.000 | 67 | 72 | 27,85 | 30,99 | 297 |
| 100.000 | 373 | 387 | 86,22 | 82,08 | 297 |

El guardado incluye serialización y sincronización. El incremental verifica 10, 100 y 1.000 entradas respectivamente. El coste de escanear solo esas ramas fue 1,88, 6,35 y 49,07 ms. El incremental incluye identidad, comparación y escritura. Las diferencias pequeñas entre ejecuciones pueden reflejar variación de I/O.

Los fixtures incluyen nombres largos, 24 niveles y tamaños variados. La caché del sistema operativo quedó sin controlar. Las primeras ejecuciones siguieron a la generación y las siguientes probablemente aprovecharon lecturas calientes. No se midió un arranque frío garantizado. Los resultados Windows no predicen el rendimiento del RK3326.

## Diario acumulado

Una ejecución con 1.000 cambios de un archivo entre 1.000 archivos estáticos. La construcción del diario tardó 66,32 s, incluidos listados y sincronizaciones. Los registros sumaron 109.000 B y el archivo alcanzó 171.719 B.

La reproducción tardó 6,91 ms. Compactar desde el índice en RAM tardó 34,65 ms y escribió 62.719 B. La carga posterior tardó 2,59 ms. Son mediciones individuales de exploración, sensibles al estado de la caché del sistema.

Para ramas muy anchas, buscar y agregar hijos sigue teniendo coste proporcional al ancho. Los deltas pequeños evitan clonar todos los nombres durante la reproducción. Los grandes conservan una ruta de reconciliación completa. Conviene medir más distribuciones antes de elegir un umbral automático de compactación.
