# Validación manual de fase 4

## Windows

Desde PowerShell, en el repositorio, ejecute `$base = & ./scripts/phase4-demo.ps1`. El script crea una carpeta nueva bajo `target/` y devuelve su ruta.

```powershell
cargo run --release -- --scan-root "$base/roms" --cache-dir "$base/cache"
```

La caché debe quedar fuera de la raíz escaneada. La primera apertura escanea los fixtures. Cierre y abra de nuevo para comprobar el origen de caché. En Start → Estado se muestran fechas, tiempos y errores.

| Mando | Teclado | Acción |
|---|---|---|
| Cruceta | Flechas | Mover el foco |
| A / B | Enter o Espacio / Escape o Retroceso | Abrir / volver o cancelar |
| X / Y | X / Y | Marcar / contexto |
| L1 / R1 | Q / E | Cambiar pestaña |
| L2 / R2 | [ / ] | Reducir / aumentar profundidad |
| Start / Select | F1 / Tab | Menú / selección individual o múltiple |

1. En Mapa cambie la profundidad entre 1 y 6. Use abajo sobre una carpeta para entrar en sus bloques visibles y arriba desde el primer hermano para volver al contenedor. Izquierda y derecha recorren hermanos.
2. Abra una carpeta con A y vuelva con B. Compruebe el foco restaurado. Abra un bloque Otros, vuelva con B y confirme que X no marca el grupo virtual.
3. En Lista compruebe el archivo vacío, el orden por tamaño y la acción de ordenar por nombre desde Y. Cambie entre Mapa y Lista conservando el contexto.
4. Marque una carpeta y un hijo en modo múltiple. Consulte el total en Inicio → Estado de índice y caché. El hijo no se suma dos veces.
5. Desde Y verifique una carpeta y actualice una rama. Modifique únicamente archivos del fixture desde otra ventana y repita. En modo Manual la navegación no verifica automáticamente.
6. Pruebe Escaneo completo, Cancelar y Compactar desde Start. Una cancelación puede tardar hasta que termine una llamada del sistema. Compruebe mensajes y recuperación de la última caché válida.
7. Redimensione a 320×240, 640×480, 720×720 y 800×480. Compruebe foco, texto, barras, menús y ausencia de solapamientos.

Para automatizar la ventana y capturar píxeles reales, use `--ui-smoke` con raíz y caché explícitas. Opcionalmente defina `RETROTREE_CAPTURE_DIR` con una carpeta de salida para imágenes PPM. El smoke test abre y redimensiona una ventana SDL2.

## Pendientes

Validación visual manual y mando físico Windows, Linux, ARM64, ROCKNIX, FAT/exFAT y cortes eléctricos reales. Las capturas automáticas Windows no sustituyen la revisión física. Eliminar manualmente el fixture generado solo después de comprobar su ruta bajo `target/`.
