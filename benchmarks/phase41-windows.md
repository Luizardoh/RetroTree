# Fase 4.1 — mediciones Windows

## Método

Windows x64, Rust 1.97.1, compilación release. Se usaron las mismas clases de fixtures de fase 4, con 1.000, 10.000 y 100.000 archivos, tres procesos por tamaño. La caché del sistema operativo y la carga del equipo quedaron sin controlar. No se midió el dispositivo ARM64. El backend SDL fue el elegido por defecto y no se registró su nombre en estas series.

El script `scripts/phase41-bench.ps1` genera datos temporales bajo `target/`, ejecuta las pruebas y elimina únicamente su carpeta identificada por marcador. Los CSV completos están en [layout](phase41-layout-windows.csv) y [frames](phase41-frame-windows.csv). La referencia anterior se conserva en [fase 4](phase4-windows.md) y sus CSV.

## Memoria del proceso

Medianas en MiB. El residente se toma al terminar el smoke SDL y el pico abarca el proceso completo. Cada proceso recorre las cuatro resoluciones. Las resoluciones anteriores y nuevas no son idénticas y las series se ejecutaron en momentos distintos.

| Archivos | Residente fase 4 | Pico fase 4 | Residente 4.1 | Pico 4.1 |
|---:|---:|---:|---:|---:|
| 1.000 | 67,64 | 67,64 | 81,74 | 81,81 |
| 10.000 | 82,32 | 82,32 | 94,71 | 95,07 |
| 100.000 | 89,17 | 89,17 | 103,25 | 103,25 |

El incremento de pico ronda 13–14 MiB. El atlas alfa final ocupa 17.280 bytes y su textura RGBA requiere 69.120 bytes de píxeles, además de la sobrecarga del renderizador. La diferencia total incluye otros cambios de dibujo, tamaños de texto, SDL y condiciones del proceso. No permite atribuir el incremento al atlas por separado.

## Geometría

Medianas en ms, área 634×310. La prueba geométrica usa la métrica lógica del índice y no mide SDL.

| Archivos | Inicial fase 4 | Inicial 4.1 | Nivel 3 fase 4 | Nivel 3 4.1 | Plano fase 4 | Plano 4.1 |
|---:|---:|---:|---:|---:|---:|---:|
| 1.000 | 0,0739 | 0,2413 | 0,0542 | 0,1912 | 0,0925 | 0,4118 |
| 10.000 | 0,1972 | 0,5360 | 0,1599 | 0,3512 | 0,6486 | 2,1717 |
| 100.000 | 0,3228 | 1,2677 | 0,2346 | 1,4972 | 4,1724 | 15,3159 |

Las mediciones cortas son sensibles a la carga del equipo. El caso plano de 100.000 entradas es especialmente costoso. La geometría se reutiliza entre frames mientras no cambie su clave.

## Dibujo

Medianas de tres procesos, 30 frames por resolución. `draw_ms` mide el envío del dibujo y `actual_fps` incluye presentación y espera. Comparación a 720×720.

| Archivos | Dibujo fase 4 ms | Dibujo 4.1 ms | FPS efectivos fase 4 | FPS efectivos 4.1 |
|---:|---:|---:|---:|---:|
| 1.000 | 0,486 | 7,576 | 58,7 | 33,7 |
| 10.000 | 1,382 | 18,984 | 58,6 | 18,4 |
| 100.000 | 0,374 | 12,645 | 58,7 | 25,4 |

El resultado muestra una regresión importante de dibujo en estas series. El texto ahora recorta por píxel y se dibujan glifos antes omitidos, lo que cambia el trabajo realizado. No se aisló el coste de cada cambio ni se controló la carga del equipo. Conviene perfilar y repetir las mediciones en XF40H antes de fijar un presupuesto de FPS o RAM.

## Capturas

Las imágenes de [screenshots/phase41](screenshots/phase41/) son lecturas reales del framebuffer SDL en Windows con renderizador software. Se usó ese renderizador porque la lectura de píxeles con D3D falló durante el redimensionado. Las capturas cubren 320×240, 640×480, 720×720 y 1280×720, además de Lista y Unidades. No son capturas de la consola.

Para repetir la prueba visual con datos temporales, ejecutar `scripts/phase4-demo.ps1` y pasar la carpeta `roms` creada a `retrotree --scan-root`. Usar el teclado o mando para recorrer Mapa, Lista, Unidades y el menú Start. Revisar las tres métricas, la expansión de Otros y el estado de caché. La validación física de fase 4.1 permanece pendiente.
