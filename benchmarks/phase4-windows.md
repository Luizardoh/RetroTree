# Fase 4 — mediciones Windows

## Condiciones

Windows x64, NTFS, AMD Ryzen 5 3400G (4 núcleos), Rust/Cargo 1.97.1, build release MSVC. SDL2 0.38 y fontdue 0.9.3. El backend gráfico fue elegido por SDL. No se midieron GPU, memoria de vídeo ni consumo energético.

Se generaron fixtures temporales con 1.000, 10.000 y 100.000 archivos, nombres largos, tamaños variados y 24 niveles de profundidad. Tres procesos por tamaño. La caché del sistema operativo quedó sin controlar y las repeticiones probablemente estuvieron calientes. El primer proceso también crea la caché si aún no existe. No se extrapolan estos datos a ROCKNIX.

La referencia de fase 3 registró 27,65 MiB de pico y 170,22 ms de carga para 100.000 archivos. Es una medición del motor sin UI y se conserva en [phase3-optimization.md](phase3-optimization.md).`n`n## Geometría y navegación

Medianas de tres procesos. Área 634×310, profundidad inicial 2. Navegación mide la búsqueda espacial en 1.000 pasos; entrada y regreso miden 100 pares de acciones sobre el estado. La expansión usa un grupo encontrado en el mapa. El caso plano reúne los archivos reales del índice en una vista de prueba y fuerza la agrupación de una carpeta muy ancha.

| Archivos | Inicial ms | Nivel 3 ms | Foco ms/paso | Entrar y volver ms | Expandir ms | Plano ms | Expandir plano ms | Bloques iniciales |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1.000 | 0.0739 | 0.0542 | 0.0023 | 0.0003 | 0.0396 | 0.0925 | 0.0318 | 233 |
| 10.000 | 0.1972 | 0.1599 | 0.0062 | 0.0004 | 0.0133 | 0.6486 | 0.3363 | 918 |
| 100.000 | 0.3228 | 0.2346 | 0.0005 | 0.0003 | 0.1052 | 4.1724 | 1.8658 | 73 |

## Render SDL2

Medianas de tres procesos, 30 frames por resolución. `draw_ms` mide el envío de dibujo antes de presentar. `draw_fps` es su inversa teórica. `period_ms` y `actual_fps` incluyen presentación, espera y límite de 60 FPS. El render normal espera eventos cuando la pantalla está estática. Los bloques dependen de la forma del árbol y de la resolución.

| Archivos | Resolución | Bloques | Dibujo ms | FPS efectivos | Periodo ms |
|---:|---:|---:|---:|---:|---:|
| 1.000 | 320×240 | 123 | 0.446 | 58.7 | 17.025 |
| 1.000 | 640×480 | 233 | 0.487 | 58.7 | 17.037 |
| 1.000 | 720×720 | 253 | 0.486 | 58.7 | 17.047 |
| 1.000 | 800×480 | 233 | 0.444 | 58.7 | 17.025 |
| 10.000 | 320×240 | 43 | 0.374 | 58.7 | 17.044 |
| 10.000 | 640×480 | 878 | 1.129 | 58.6 | 17.061 |
| 10.000 | 720×720 | 1073 | 1.382 | 58.6 | 17.073 |
| 10.000 | 800×480 | 1053 | 1.286 | 58.6 | 17.076 |
| 100.000 | 320×240 | 43 | 0.361 | 58.6 | 17.058 |
| 100.000 | 640×480 | 73 | 0.327 | 58.7 | 17.046 |
| 100.000 | 720×720 | 93 | 0.374 | 58.7 | 17.045 |
| 100.000 | 800×480 | 73 | 0.322 | 58.8 | 17.018 |

## Memoria del proceso

Medianas de tres procesos, MiB. El pico SDL incluye todo el smoke test y las cuatro resoluciones. El residente se toma al terminar el recorrido. La diferencia de picos compara procesos distintos con el motor de carga sin interfaz. No representa exclusivamente memoria de la geometría ni incluye memoria de vídeo dedicada.

| Archivos | Motor pico | SDL residente | SDL pico | Diferencia de picos |
|---:|---:|---:|---:|---:|
| 1.000 | 4.27 | 67.64 | 67.64 | 63.38 |
| 10.000 | 6.84 | 82.32 | 82.32 | 75.49 |
| 100.000 | 27.79 | 89.17 | 89.17 | 61.39 |

El pico gráfico supera el objetivo preliminar de RAM de PROJECT.md. La geometría por sí sola es pequeña en el escenario jerárquico; el proceso incorpora SDL, el renderizador y las estructuras de fontdue. Falta aislar el coste de cada componente y medir el dispositivo ARM64. En el caso plano de 100.000 archivos, revisar la latencia de expansión y el tamaño del conjunto temporal antes de ampliar el presupuesto de bloques.

## Reproducción y límites

Ejecutar `./scripts/phase4-bench.ps1` desde PowerShell. Los CSV completos son [geometría](phase4-layout-windows.csv) y [frames](phase4-frame-windows.csv). Se crean y eliminan exclusivamente fixtures propios bajo target/. La medición del motor mantiene los datos en RAM y la prueba plana agrega vistas temporales. No se controla la caché de disco ni se mide latencia física del mando.

Capturas reales de SDL2: [320×240](screenshots/map-320x240.png), [640×480](screenshots/map-640x480.png), [720×720](screenshots/map-720x720.png), [800×480](screenshots/map-800x480.png), [Lista](screenshots/list.png), [Unidades](screenshots/units.png). La revisión visual manual y las pruebas de hardware siguen pendientes.
