# RetroTree — interfaz y controles (v0.1)

## Principios acordados
Diseñar para pantalla pequeña horizontal y control digital, no copiar UI de escritorio. Vista principal: Treemap de /roms/; lista como alternativa accesible cuando los bloques son pequeños. No exigir ratón, táctil, analógicos ni teclado. Toda acción esencial debe ser alcanzable con los controles definidos.

## Mapeado propuesto
| Entrada | Acción en vista principal |
|---|---|
| D-pad | Foco espacial (lista: arriba/abajo; menús: navegar) |
| A | Abrir carpeta; archivo: mostrar detalle; confirmar |
| B | Cerrar modal o regresar al directorio padre; en raíz, menú/salida confirmada |
| X | Marcar/desmarcar elemento |
| Y | Abrir menú contextual |
| L1 / R1 | Pestaña anterior / siguiente |
| L2 / R2 | Reducir / aumentar profundidad del Treemap |
| Start | Menú general/configuración/salida |
| Select | Alternar selección individual/múltiple |

Este mapa es propuesta de UX; el conjunto de hardware (D-pad + ABXY + 4 hombros + Start/Select) sí fue fijado por el usuario. Las teclas extra no sustituyen acciones esenciales. No se exige analog input. No asumir orden físico A/B/X/Y aun cuando SDL normalice controles: mostrar instrucciones según perfil real. En Windows ofrecer asignaciones de teclado documentadas y GameController/Joystick para pruebas; compatibilidad con dispositivos que SDL exponga como teclado o ejes digitales mediante mapeado adaptable.

## Pantallas
- Inicio / mapa: ruta lógica, raíz activa, espacio de volumen libre/total, tamaño de carpeta indexada, estado de caché, Treemap, detalle del foco, leyenda de acciones. Separar capacidad global de datos del alcance indexado.
- Lista: mismos elementos, tamaño, tipo, marcas y orden por tamaño, scroll/virtualización; alternativa para navegar el 100% de entradas.
- Unidades: /roms y /roms2 si son distintos, montajes aprobados, espacio disponible, estado, acceso bajo demanda. Mostrar alias sin duplicar tamaños. Otras raíces de solo lectura salvo autorización explícita.
- Tipos: propuesta para versión posterior; si no se implementa aún, L1/R1 recorren solo pantallas disponibles.
- Información/contexto: detalles, marcar, refrescar carpeta (inmediato o recursivo explícito), abrir en vista alternativa y eliminar cuando autorizado. Renombrar/mover quedan fuera del MVP.
- Ajustes: perfil de control, selector de raíces, modo de indexación, reescaneo, limpiar caché propio, información de versión y salida.
- Escaneo: progreso (conteo, ruta actual resumida, tamaño observado, estado; porcentaje solo si se conoce total), cancelar, visualizar snapshot sin movimientos de foco inesperados.
- Eliminación: previsualización y confirmación con cancelación predeterminada; progreso, errores por operación y resultado real. No confundir estimación con espacio liberado medido.

## Wireframe conceptual (no arte definitivo)
```text
┌──────────────────────────────────────────┐
│ RetroTree    Mapa · Lista · Unidades     │
│ /roms/           18 GiB libres / 119 GiB │
│ ┌─────────────────┬────────────┬────────┐│
│ │ PSP             │ Dreamcast  │ PSX    ││
│ │ 38 GiB          │ 24 GiB     │18 GiB  ││
│ ├─────────┬───────┴────┬───────┴────────┤│
│ │ Ports   │ GBA        │ Otros          ││
│ └─────────┴────────────┴────────────────┘│
│ PSP · carpeta · 38 GiB   [Datos en caché]│
│ A Abrir   B Atrás   X Marcar   Y Opciones│
└──────────────────────────────────────────┘
```
Wireframe ilustrativo, no áreas a escala ni tamaños definitivos. Buscar legibilidad a 320×240 como objetivo preliminar y adaptar al viewport real; no prometer esa resolución hasta medir. Usar unidades coherentes (GiB/MiB para base 1024; distinguir GB decimal si se ofrece). Truncar textos y mostrar nombres completos en detalle.

## Treemap y foco
- Algoritmo Squarified Treemap: ordenar tamaños positivos de forma estable, dividir área proporcional y minimizar relaciones extremas. Probar sumas, bounds y ausencia de solapamientos; redondeo de píxeles sin huecos indebidos.
- Mostrar nivel actual y subdivisiones según profundidad. Mantener separación/grosor de bordes legible. Agrupar elementos demasiado pequeños como «Otros» virtual, nunca como un objeto físicamente borrable. A abre lista de esos elementos. Mostrar también entradas tamaño cero en lista; no inventar espacio.
- Foco por D-pad: considerar semiplano direccional, bordes compartidos, solapamiento perpendicular/distancia; desempate determinista. Evitar saltos arbitrarios; no circular en el borde salvo opción acordada.
- Mantener foco al cambiar mapa/lista o refrescar, preferir mismo NodeId; si desaparece, seleccionar vecino o padre válido. Distinguir claramente foco, marca y estado inaccesible mediante borde/forma además de color.
- Profundidad aumenta subdivisiones sin escanear automáticamente todos los descendientes; indicar ramas incompletas y ofrecer refresco explícito.
- Selección múltiple y foco son independientes. Definir marcas dentro de una raíz/volumen (MVP); limpiar o pedir confirmación al cambiar volumen. Evitar contabilizar hijo y su ancestro dos veces.
- Ninguna pulsación directa borra datos. Propuesta: elegir Eliminar en Y, ver previsualización, enfocar Confirmar, soltar A previo y mantener A 2 s, B cancela; no aceptar auto-repetición como confirmación. Accesibilidad y tiempo pueden ajustarse después.

## Perfil y remapeo
Mapear entradas a acciones (NAV_*, CONFIRM, BACK, MARK, CONTEXT, PREV_TAB, NEXT_TAB, DEPTH_DEC, DEPTH_INC, MENU, SELECT_MODE). Asistente de remapeo para mandos desconocidos, sin dejar usuario sin BACK/CONFIRM; valores por defecto y restauración. Persistir perfiles bajo ID estable de dispositivo cuando sea posible. Implementar repetición controlada solo para navegación, no para acciones destructivas. Presentación de botones según perfil, no suposición de hardware.

## Diseño pendiente
Paleta, tipografía, contraste, tamaño mínimo, estilo de bloques y densidad visual. Proponer mockups originales al usuario antes de comprometer diseño final. No duplicar interfaz de herramientas Windows. Comprobar fuentes/licencias y escalado en la consola.
