# Validación manual del diagnóstico SDL

Desde PowerShell, en la raíz del repositorio

~~~powershell
$root = ./scripts/create-scan-demo.ps1 -Files 10000
cargo run -- --scan-root "$root"
~~~

El script crea una carpeta nueva bajo target con datos sintéticos. Para observar un escaneo más largo y cancelar con tiempo, usar `-Files 100000` al crearla. La creación de archivos puede tardar y ocupar espacio.

1. Comprobar raíz, ruta actual, estado, archivos, directorios, tamaño lógico, tiempo y velocidad. En Windows el tamaño físico aparece como no disponible.
2. Redimensionar la ventana y pulsar teclas. F11 alterna pantalla completa. La línea ENTRADA muestra la última tecla.
3. Durante el escaneo pulsar C o Escape. Debe aparecer CANCELADO y el resultado parcial. R inicia otro escaneo cuando termina.
4. Dejar terminar y comprobar el orden descendente de los directorios de primer nivel. Escape cierra la ventana cuando el escaneo terminó.
5. El directorio creado permanece en target para inspección. Si se desea eliminarlo, verificar primero su ruta y el marcador .retrotree-demo. El programa no ofrece borrado.

El modo sin argumentos conserva el diagnóstico SDL original y no escanea archivos. `--scan-root` exige una ruta absoluta explícita y rechaza raíces de volumen.

La prueba automatizada visible se ejecuta con `./scripts/sdl-scan-smoke.ps1`. Crea y limpia sus propios fixtures y envía eventos SDL de redimensionado, teclado y cancelación. Requiere una sesión gráfica Windows disponible.
