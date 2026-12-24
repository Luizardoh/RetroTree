# Fase 5 — medición de actualización localizada en Windows

Medición reproducible sobre fixtures temporales, sin tocar archivos del usuario.

- Fixture: seis carpetas con 200 archivos de 128 bytes cada una, 1.200 ROM ficticias.
- Cambio: dentro de `group-0`, se quita una entrada y se añaden entradas de prueba.
- Comparación: `Session.update("group-0", true, ...)` frente a apertura completa del escáner/caché.
- Se ejecutaron tres muestras y se informa la mediana.
- Resultado observado: rama localizada, 203 entradas y 46.684 µs; recorrido completo, 1.209 entradas y 118.257 µs.
- En esta ejecución la actualización localizada observó cerca de 6 veces menos entradas y tardó cerca de 2,5 veces menos. Los tiempos dependen del host y no predicen la latencia de una microSD.

Comando de prueba:

```powershell
$env:CARGO_HOME = (Resolve-Path .cargo-home).Path
cargo test --offline --locked --test phase5_local_update -- --nocapture
```

La prueba crea y elimina exclusivamente un directorio temporal propio.
