# RetroTree — Registro de incidencias pendientes

Este documento registra defectos, problemas de usabilidad y pequeñas mejoras detectadas durante las pruebas. Complementa CHANGELOG.md, PROGRESS.md y ROADMAP.md.

## Estados

- Pendiente — registrada, sin corrección implementada.
- En investigación — se está comprobando la causa o el comportamiento.
- Corregida — corrección implementada con evidencia técnica. Si requiere prueba física, permanece en este estado hasta validarla.
- Validada — criterios de aceptación comprobados, incluida la validación física cuando corresponda.

Conservar las incidencias corregidas y validadas en el historial. Registrar la versión de resolución y la evidencia de validación al avanzar de estado.

## Incidencias registradas

### RT-001 — Ausencia del atajo START + SELECT para salir

- **Componente** Analizador
- **Tipo** Defecto funcional de compatibilidad
- **Prioridad** Baja
- **Estado** Corregida en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.2
- **Versión de resolución** 0.1.0-alpha.4

#### Comportamiento observado

La combinación START + SELECT no permite cerrar RetroTree. Esta combinación es habitual en PortMaster y otras herramientas para retroconsolas.

#### Comportamiento esperado

Permitir cerrar RetroTree mediante START + SELECT y conservar la opción Salir del menú principal.

#### Criterios de aceptación

- Reconocer la combinación independientemente del orden de pulsación.
- Evitar que la combinación active simultáneamente el menú principal o el cambio de modo de selección.
- Ejecutar el procedimiento normal de cierre de la aplicación.
- No interrumpir abruptamente escrituras de caché ni operaciones destructivas.
- Gestionar de forma segura las operaciones en curso.
- Evitar activaciones repetidas mientras se mantienen pulsados ambos botones.
- Validar físicamente el comportamiento en ROCKNIX.

Evaluar posteriormente la conveniencia de compartir este comportamiento con RetroTree Manager.

### RT-002 — Organización poco intuitiva de los modos de escaneo

- **Componente** Analizador
- **Tipo** Usabilidad
- **Prioridad** Baja
- **Estado** Corregida en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.2
- **Versión de resolución** 0.1.0-alpha.4

#### Comportamiento observado

Los modos Inteligente, Manual y Completo aparecen como opciones independientes del menú principal. Su denominación no explica suficientemente que controlan el comportamiento de escaneo. La utilización simultánea de colores verdes y celestes genera ruido visual.

Queda pendiente auditar el comportamiento actual de creación y actualización del índice frente a las definiciones siguientes. Registrar aquí cualquier discrepancia funcional que se confirme, con su evidencia.

#### Comportamiento esperado

Sustituir las tres opciones independientes por una única entrada que muestre el modo activo, por ejemplo, «Modo de escaneo: Inteligente».

Al pulsar A sobre la entrada, abrir el submenú «Modo de escaneo» con las opciones Inteligente, Manual y Completo.

#### Creación inicial del índice

Cuando no exista una caché válida para la raíz autorizada, realizar un escaneo profundo inicial para construir el índice base, independientemente del modo configurado. Este escaneo no cambia automáticamente la preferencia del usuario al modo Completo.

El modo predeterminado será Inteligente cuando no exista una preferencia guardada. Las siguientes ejecuciones deben aprovechar la caché disponible y respetar cualquier otro modo elegido explícitamente por el usuario.

#### Modos de actualización posteriores

**Inteligente**

- Cargar la caché existente.
- Verificar cambios de forma asíncrona al iniciar y navegar.
- Profundizar selectivamente en directorios con cambios detectables.
- Indexar recursivamente las carpetas nuevas detectadas.
- Evitar escaneos completos innecesarios.

**Manual**

- Cargar la caché existente.
- No realizar verificaciones automáticas.
- Actualizar cuando el usuario solicite una operación de escaneo.

**Completo**

- Realizar un escaneo profundo de la raíz autorizada al iniciar.
- Advertir que la operación puede tardar varios minutos.
- Mantener la interfaz receptiva durante el escaneo.

#### Criterios de aceptación

- Mostrar únicamente el modo activo en el menú principal con su color neutro habitual.
- No colorear el valor activo en verde ni celeste dentro del menú principal.
- Diferenciar el foco de navegación del modo activo dentro del submenú.
- Confirmar el cambio mediante A y cancelar mediante B sin modificar el modo activo.
- Persistir el modo seleccionado.
- Mostrar, si el espacio lo permite, una breve descripción del modo enfocado.
- Mantener la lógica de escaneo conforme a las definiciones anteriores.
- Permitir actualizaciones explícitas de directorios en todos los modos.
- Mantener la reconciliación obligatoria después de una eliminación.
- Evitar operaciones de escaneo al enfocar opciones del submenú.
- Diferenciar el modo configurado de la operación de escaneo en ejecución.
- Distinguir una caché incompleta de una caché inexistente.
- Evitar monitorización continua y escrituras innecesarias en la tarjeta SD.
- Validar la legibilidad en las resoluciones soportadas.

### RT-003 — Elementos de tamaño cero inaccesibles desde el treemap

- **Componente** Analizador
- **Tipo** Usabilidad / representación gráfica
- **Prioridad** Baja
- **Estado** Regresión corregida en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.3
- **Versión de resolución** 0.1.0-alpha.5

#### Comportamiento observado

La agrupación inicial funcionaba, pero su construcción recursiva mezclaba nodos de distintos padres. Con 5.000 archivos vacíos en veinte subdirectorios, la agrupación mostraba 5.119 descendientes bajo la ruta de la raíz. Al abrirla, la interfaz cambiaba de forma implícita a Lista y al volver a Mapa no había bloques visibles.

#### Causa identificada

Es un defecto de representación. El índice conservaba las relaciones padre-hijo y las rutas reales. El recolector de bloques vacíos recorría recursivamente y reunía todos los descendientes en un `Target::Empty`, por lo que la ubicación virtual retenía la ruta de la raíz y una lista aplanada. Las rutas destructivas se derivan de nodos reales y la vista previa individual exige `Target::Node`; la agrupación virtual no puede convertirse en un target de borrado. Los miembros individuales siguen sujetos a la autorización, identidad y previsualización existentes.

#### Corrección

Agrupar solo hijos directos del mismo directorio. Dentro del grupo, mostrar bloques iguales de acceso, indicados como no proporcionales, sin alterar tamaños ni estadísticas. A conserva Mapa; L1/R1 cambian de vista y B vuelve al contexto previo.

#### Criterios de aceptación

- No asignar tamaños ficticios a los elementos.
- No alterar las estadísticas ni los porcentajes reales de almacenamiento.
- Mantener accesibles los elementos de tamaño cero desde la lista.
- Permitir navegar hacia carpetas vacías desde el mapa.
- Contemplar directorios que contienen exclusivamente elementos de tamaño cero.
- Respetar la métrica lógica o física activa.
- No confundir tamaño cero con tamaño desconocido o índice incompleto.
- No permitir eliminar directamente el grupo virtual.
- Mantener las protecciones de selección y eliminación de elementos reales.
- No requerir escaneos adicionales para generar el grupo.
- Validar la navegación mediante D-Pad y joystick.
- Probar nombres repetidos en directorios distintos y confirmar que ningún grupo contiene descendientes de varios padres.
- Validar la navegación física en XF40H.

### RT-005 — La lista no se redibuja durante repetición sostenida

- **Componente** Analizador
- **Tipo** Usabilidad / rendimiento percibido
- **Prioridad** Alta
- **Estado** Corregido en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.4
- **Versión de resolución** 0.1.0-alpha.5

#### Comportamiento observado

Al mantener D-Pad o stick izquierdo en Lista, el foco avanzaba mientras las filas visibles permanecían congeladas. Al soltar, la vista saltaba a la posición alcanzada.

#### Causa identificada

La repetición temporizada de `NavigationEdges` llamaba a `App::action`, pero no marcaba `redraw` ni reconstruía la ventana de filas visibles. El siguiente evento de liberación actualizaba las filas y revelaba el salto. El ordenamiento de la lista no se repetía en cada movimiento de foco.

#### Corrección

Cada repetición actualiza las filas visibles y solicita render. El bucle procesa un máximo de 128 eventos SDL por iteración para dar oportunidad de dibujar entre ráfagas. El orden completo permanece en la reconstrucción de escena, no en cada movimiento.

### RT-004 — Navegación bloqueada durante la verificación automática Smart

- **Componente** Analizador
- **Tipo** Usabilidad / concurrencia de interfaz
- **Prioridad** Alta
- **Estado** Corregido en código; validación física pendiente
- **Detectado en** 0.1.0-alpha.3
- **Versión de resolución** 0.1.0-alpha.4

#### Comportamiento observado

Al iniciar con una caché válida en modo Smart, la aplicación lanza comprobaciones automáticas. Mientras el trabajador está activo, el usuario no puede navegar normalmente por el índice cargado.

#### Causa identificada

La interfaz transfiere la sesión del índice al trabajador y sus acciones de navegación requieren una sesión presente en la interfaz. La comprobación puede seguir mostrando la escena construida desde la caché, pero la interfaz no aplica sus resultados progresivamente.

#### Comportamiento esperado

Permitir navegar de inmediato con el índice de caché mientras Smart comprueba cambios en segundo plano. Mantener la separación entre navegación de solo lectura y operaciones destructivas que requieran serialización o validación adicional.

#### Criterios de aceptación

- La caché válida queda disponible para navegación al terminar de cargar, aunque Smart continúe.
- La navegación y apertura de directorios no cancelan ni esperan la comprobación automática.
- Los resultados se reconcilian con el foco y la ubicación vigentes cuando sea seguro.
- La interfaz informa del progreso sin hacer pasar contadores por un total acumulado si se reinician por directorio.
- Se puede identificar en diagnóstico la ruta, motivo y duración de las verificaciones.
- Las restricciones de operaciones destructivas se mantienen independientes del acceso de solo lectura.
- Se valida el comportamiento en XF40H.


### RT-006 — Espacio vacío en el treemap de directorios con contenido de tamaño cero

- **Componente** Analizador / Treemap
- **Tipo** Usabilidad / representación gráfica
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Beta 1** No bloqueante
- **Alpha 7** Mejora candidata

#### Comportamiento observado

Cuando todos los elementos de un directorio tienen tamaño cero, el área principal del treemap queda vacía y la agrupación aparece únicamente en la parte inferior.

#### Propuesta de resolución

Evaluar el uso del área disponible para presentar la agrupación de elementos vacíos, sin asignar tamaños ficticios ni alterar las estadísticas de almacenamiento.

#### Geometría orientada a la legibilidad

Evaluar una cuadrícula uniforme de bloques preferentemente rectangulares y horizontales. Al representar elementos de 0 B existe libertad para distribuirlos visualmente sin asignarles tamaño de almacenamiento.

- Aprovechar el área disponible y facilitar la lectura de nombres completos o multilínea.
- Distribuir los elementos de forma regular y predecible.
- Evitar deformaciones arbitrarias en las últimas filas o columnas.
- Mantener la jerarquía real del sistema de archivos.
- No asignar tamaños ficticios a los elementos de 0 B.

Evaluar diferentes resoluciones, cantidades de elementos y longitudes de etiquetas antes de elegir la geometría.
#### Criterios de aceptación

- Mostrar la agrupación en el área disponible cuando todos los elementos tengan tamaño cero.
- Conservar los tamaños y porcentajes reales.
- Mantener la navegación y selección segura de los elementos reales.

### RT-007 — Distribución geométrica irregular de elementos de tamaño cero

- **Componente** Analizador / Treemap
- **Tipo** Defecto visual / distribución geométrica
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Beta 1** No bloqueante
- **Alpha 7** Mejora candidata

#### Comportamiento observado

Al expandir una agrupación virtual con numerosos elementos de tamaño cero, los rectángulos presentan irregularidades en dimensiones y alineación. Aunque todos tienen tamaño lógico y físico de 0 B en el caso observado, aparecen discontinuidades entre filas y columnas.

#### Posible causa

La reutilización de Squarified Treemap podría generar inconsistencias por pesos visuales equivalentes, redondeo a píxeles enteros o distribución del espacio residual. Auditar la implementación antes de confirmar la causa.

#### Propuesta de resolución

Evaluar una cuadrícula uniforme para elementos de tamaño cero dentro de agrupaciones virtuales. Calcular sus dimensiones según la cantidad de elementos y la relación de aspecto del área disponible, distribuyendo los píxeles residuales de forma determinista.

#### Criterios de aceptación

- Mantener alineación consistente entre filas y columnas.
- Minimizar diferencias dimensionales por redondeo a píxeles enteros.
- Evitar solapamientos, discontinuidades y espacio residual innecesario.
- Mantener una navegación espacial predecible mediante D-Pad y joystick.
- Preservar identidad, jerarquía y selección de los elementos reales.
- No introducir tamaños ficticios en el índice ni modificar estadísticas.
- No alterar Squarified Treemap para elementos de tamaño positivo.
- Mantener un coste de cálculo y memoria adecuado para RK3326 con 1 GB de RAM.

#### Caso de reproducción

Expandir la agrupación de elementos vacíos de /roms/RetroTree_TEST_52/dir_10, con 240 archivos de 0 B y pantalla de 720 × 720 píxeles. El defecto se aprecia especialmente en las regiones inferiores y derechas.

#### Impacto

Afectación estética y posible reducción de la predictibilidad de la navegación espacial. No hay evidencia de corrupción del índice, pérdida de datos ni alteración de estadísticas.


### RT-008 — Aprovechamiento insuficiente del espacio para etiquetas del treemap

- **Componente** Analizador / Treemap / Renderizado de texto
- **Tipo** Usabilidad / Layout / Legibilidad
- **Prioridad** Media
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Beta 1** Condicional a que las etiquetas permitan identificar y operar los elementos en resoluciones objetivo

#### Comportamiento observado

Las etiquetas de archivos y directorios se limitan a una línea en la parte superior de sus rectángulos. Los nombres largos se truncan con puntos suspensivos aunque exista espacio vertical disponible. En los archivos, que son nodos hoja, queda superficie interior sin aprovechar.

#### Propuesta de resolución

Diferenciar la representación según el tipo de nodo.

**Archivos**

- Ajustar el texto en varias líneas según el ancho y alto disponibles.
- Aprovechar la superficie interior para mostrar la mayor cantidad posible del nombre.
- Permitir saltos de línea en nombres sin espacios.
- Aplicar puntos suspensivos al final de la última línea visible cuando el nombre no quepa completo.
- Respetar el espacio de iconos e indicadores de selección.

**Directorios**

Añadir una opción persistente en el menú principal, «Etiquetas de directorios», con «Una línea» como valor predeterminado y «Hasta dos líneas» como alternativa.

Con dos líneas habilitadas, usar la segunda únicamente cuando el nombre la necesite y exista espacio. Recalcular el área interior útil según la altura efectiva de la etiqueta y redistribuir los rectángulos descendientes en el espacio restante. Truncar al final de la segunda línea si todavía es necesario.

Mantener las dimensiones exteriores del directorio y las proporciones relativas de almacenamiento de sus descendientes.

#### Geometría orientada a la legibilidad

Evaluar si el algoritmo Squarified Treemap puede favorecer rectángulos moderadamente alargados en horizontal cuando permitan etiquetas más legibles y un mejor uso del espacio. La optimización de la relación de aspecto debe considerar también la utilidad del treemap para navegar y explorar archivos.

- Favorecer el espacio horizontal para las etiquetas.
- Combinar esta estrategia con el texto multilínea para archivos y mantener la opción de hasta dos líneas para directorios.
- Evitar rectángulos excesivamente estrechos o alargados que dificulten la navegación.
- Preservar la proporcionalidad de las superficies respecto al tamaño real y los porcentajes representados.
- Mantener la estabilidad geométrica y la navegación espacial con D-Pad y joystick.

Evaluar la adaptación de los criterios de optimización existentes sin añadir complejidad o costes de procesamiento desproporcionados. Comparar distintas resoluciones, cantidades de elementos y longitudes de etiquetas antes de fijar relaciones de aspecto.
#### Criterios de aceptación

- Usar las métricas reales de la fuente para calcular el ajuste.
- Respetar los límites geométricos y el clipping de cada rectángulo.
- Evitar superposiciones entre texto, iconos, indicadores, bordes y descendientes.
- No reducir arbitrariamente el tamaño de la fuente.
- Contemplar nombres largos, nombres sin espacios, caracteres Unicode y rectángulos pequeños.
- Mantener la navegación espacial con D-Pad y joystick después de recalcular la geometría.
- Conservar el foco y la selección al modificar la configuración.
- Persistir la configuración entre sesiones.
- No requerir un nuevo escaneo ni modificar la caché del índice.
- Evitar recalcular el ajuste en cada fotograma cuando geometría y contenido no cambien.
- Mantener un coste de cálculo y memoria adecuado para RK3326 con 1 GB de RAM.
- Aplicar el comportamiento a los elementos reales de agrupaciones virtuales de tamaño cero.

#### Impacto

Reducción de la legibilidad y desaprovechamiento de superficie gráfica, especialmente en pantallas pequeñas y archivos con nombres largos. No hay evidencia de afectación a la integridad del índice ni a las estadísticas de almacenamiento.

Mejora candidata para Alpha 8. La decisión de bloqueo de Beta 1 depende de la legibilidad efectiva en las resoluciones objetivo; no queda clasificada como bloqueante solo por ser una mejora visual.


### RT-009 — Metadatos obsoletos en la reconciliación posterior a eliminación

- **Componente** Analizador / Eliminación segura / Reconciliación del índice
- **Tipo** Usabilidad / Diagnóstico funcional
- **Prioridad** Alta tras auditoría de coherencia del índice
- **Estado** Validada físicamente en XF40H con Alpha 6
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** 0.1.0-alpha.6
- **Beta 1** Bloqueante resuelto en los escenarios físicos evaluados
- **Pruebas automatizadas** La reconciliación localizada con fixture temporal pasa en Windows; no ejecuta el backend Linux de borrado

#### Comportamiento observado

Durante las pruebas físicas en XF40H, con el modo de escaneo Manual activo, se intentó eliminar el directorio vacío RetroTree_TEST_52/dir_10 después de eliminar previamente su contenido mediante RetroTree.

La operación fue rechazada con el mensaje técnico `target changed since index observation`. Después de ejecutar manualmente «Reescanear directorio», la eliminación se completó correctamente.

#### Causa identificada y corrección

Después de borrar dentro de un directorio, el worker actualizaba el listado del directorio afectado, pero no refrescaba primero la entrada de ese directorio almacenada por su padre. La marca de modificación quedaba obsoleta y una eliminación consecutiva rechazaba de forma segura el objetivo.

La reconciliación ahora actualiza en orden superficial los directorios padre afectados y después vuelve a recorrer de forma localizada los directorios objetivo que aún existen. Así se refrescan las marcas de cada borde padre-hijo y las ramas parciales pueden quedar completas. Se conservan las comprobaciones destructivas existentes.

#### Validación física — 27 de diciembre de 2026

Versión 0.1.0-alpha.6, XF40H con RK3326 ARM64 y ROCKNIX/AURKNIX. Todas las pruebas se realizaron en modo Manual.

1. Eliminación individual consecutiva de archivos y del directorio contenedor sin reescaneo — superada.
2. Eliminación múltiple de archivos y del directorio contenedor sin reescaneo — superada.
3. Persistencia de metadatos corregidos tras cerrar y abrir el Analizador — superada.
4. Reconciliación de varios niveles y eliminación del directorio padre sin reescaneo — superada.
5. Protección ante modificaciones externas posteriores a la indexación — superada.

En la quinta prueba, el directorio contenía original.bin al indexarse. Se añadió externo.bin por SSH. RetroTree rechazó la eliminación con `target changed since index observation`; SSH confirmó que ambos archivos seguían intactos. La reconciliación mostró ambos archivos sin reescaneo manual. El segundo intento eliminó el directorio y SSH confirmó su ausencia.

#### Reconciliación después del rechazo

En src/gui/worker.rs, Job::Delete registra los objetivos intentados antes de llamar al backend. Incluso si este rechaza un objetivo, delete_reconciliation_paths reúne sus padres y abuelos, elimina duplicados y los ordena por profundidad. El worker actualiza sus listados y vuelve a recorrer los directorios objetivo que aún existen. Esta reconciliación posterior a una operación ocurre también en Manual, independientemente de las verificaciones automáticas ordinarias de Smart. El rechazo conserva las comprobaciones de identidad y metadatos. Si falla la reconciliación, se registra el error y se intenta recuperar la sesión de caché.

La validación cubre los escenarios evaluados y no constituye una certificación exhaustiva de seguridad del subsistema.

#### Criterios de aceptación

- Mantener intactas las garantías de seguridad de eliminación.
- Conservar las comprobaciones de identidad y metadatos.
- Refrescar después de una eliminación los metadatos de los directorios padre y sus entradas descendientes afectadas.
- Conservar el rechazo seguro ante cambios concurrentes o discrepancias no atribuibles a la operación propia.
- Cubrir eliminaciones consecutivas, eliminaciones parciales y persistencia del índice.
- No iniciar automáticamente un escaneo en modo Manual sin autorización del usuario.
- Contemplar la futura internacionalización de los mensajes.


### RT-010 — Desplazamiento espacial incorrecto en los límites del treemap

- **Componente** Analizador / Treemap / Navegación espacial
- **Tipo** Defecto de comportamiento
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Beta 1** No bloqueante
- **Alpha 7** Objetivo propuesto

#### Comportamiento observado

Al alcanzar el extremo derecho del treemap y seguir pulsando derecha, el foco se desplaza a un elemento aparentemente inferior. El movimiento resulta incoherente con la dirección solicitada.

#### Posible causa

La búsqueda y puntuación de vecinos podría admitir candidatos fuera de la dirección solicitada, aplicar un mecanismo alternativo incorrecto o usar criterios geométricos insuficientemente restrictivos. Auditar antes de confirmar la causa.

#### Comportamiento esperado

Si no existe un vecino espacial válido en la dirección solicitada, mantener el foco en el elemento actual.

#### Criterios de aceptación

- Respetar las cuatro direcciones cardinales.
- No desplazar el foco hacia una dirección incompatible con la entrada.
- No aplicar navegación circular en Mapa.
- Mantener el foco cuando no exista candidato válido.
- Preservar la navegación entre nodos reales y agrupaciones virtuales.
- No modificar la jerarquía de navegación.
- Aplicar el mismo comportamiento al D-Pad y al joystick izquierdo.
- Contemplar pulsaciones individuales y repetición sostenida.
- Validar los cuatro extremos y distribuciones de geometría irregular.

### RT-011 — Ausencia de navegación circular en la vista Lista

- **Componente** Analizador / Lista / Navegación lineal
- **Tipo** Mejora de usabilidad
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Beta 1** No bloqueante
- **Alpha 7** Mejora candidata

#### Comportamiento observado

La navegación vertical se detiene en el primer y último elemento de la lista.

#### Propuesta de resolución

Implementar navegación circular en Lista.

- Desde el primer elemento, pulsar arriba para enfocar el último.
- Desde el último elemento, pulsar abajo para enfocar el primero.

#### Criterios de aceptación

- Actualizar inmediatamente el scroll para mantener visible el elemento enfocado.
- Aplicar el mismo comportamiento al D-Pad y al joystick izquierdo.
- Mantener una respuesta visual fluida durante la repetición sostenida.
- Contemplar listas vacías y listas con un solo elemento.
- Respetar el orden actual y el contexto de navegación.
- Conservar las selecciones al realizar el salto circular.
- No reconstruir ni reordenar innecesariamente la lista al cambiar el foco.
- No extender el comportamiento a Mapa ni a otros menús sin una decisión explícita.


### RT-012 — Retroalimentación visual insuficiente durante operaciones de eliminación

- **Componente** Analizador / Eliminación segura / Interfaz de progreso
- **Tipo** Usabilidad / Estado de operaciones asíncronas
- **Prioridad** Media tras auditoría de la prueba observada
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Alpha 7** Mejora candidata, sujeta a validación con una eliminación permitida

#### Comportamiento observado

En XF40H se intentó eliminar una selección de 250 archivos de prueba. RetroTree rechazó la operación con «Elija como máximo 128 elementos por operación». La prueba no demuestra un bloqueo durante la eliminación ni una ausencia de progreso en una operación iniciada.

La interfaz de progreso durante eliminaciones efectivamente iniciadas queda como mejora propuesta para Alpha 7. Su necesidad y alcance deben validarse con operaciones permitidas.

#### Impacto potencial

Sin información suficiente durante una eliminación real, el usuario podría repetir acciones, cerrar la aplicación o apagar el dispositivo mientras se modifica el sistema de archivos o se reconcilia la caché.

#### Propuesta de resolución

Reutilizar la infraestructura asíncrona y los componentes visuales disponibles para mostrar preparación y revalidación, eliminación física, reconciliación del índice, persistencia de la caché y resultado final.

Mostrar progreso determinado si existe un total fiable de elementos e indeterminado en caso contrario. Informar de elementos procesados, eliminados y fallidos, nombre o ruta actual, etapa y cancelación cuando sea segura. Los bytes no bastan para medir el trabajo, pues los archivos de 0 B también requieren operaciones.

#### Auditoría del límite de 128

- En src/gui/mod.rs, App::confirm_delete comprueba paths.len() > 128 antes de construir los DeleteTarget. Es un literal en la interfaz. Se aplica después de normalize_selected_paths para la selección múltiple y antes de filtrar los tipos de objetivo admitidos. Para el elemento enfocado se crea una sola ruta.
- src/browser.rs, normalize_selected_paths, filtra rutas inválidas, ordena por profundidad y elimina duplicados y descendientes de padres seleccionados. Por tanto, el límite cuenta las rutas raíz normalizadas de la operación, no necesariamente todas las marcas originales.
- src/gui/worker.rs, Job::Delete, itera los objetivos. src/storage/linux.rs, LinuxStorage::delete y delete_entry, recorren recursivamente el directorio mediante llamadas por entrada. No se encontró allí un límite de 128 descendientes. Un directorio cuenta como un objetivo de la interfaz aunque contenga más de 128 elementos.
- El límite se introdujo en el commit 6438ce664192227f10e4498b5153cdbd18f47fb2 (feat: implement safe deletion and localized index refresh) junto con la eliminación segura. El motivo concreto de elegir 128 no está documentado. La revisión del cambio y de FILESYSTEM.md, ARCHITECTURE.md y UI_SPEC.md no encontró una justificación específica para el valor 128. No hay evidencia documentada de que derive de memoria, rendimiento, seguridad o de un requisito del RK3326 con 1 GB de RAM. El límite de 128 eventos SDL por iteración es independiente.
- El mensaje indica el máximo, aunque puede aclarar que cuenta objetivos normalizados y sugerir dividir la selección en lotes. La comprobación sucede antes de la confirmación y del trabajo físico.
- DeleteProgress en src/storage/mod.rs informa archivos, directorios y bytes. El trabajador acumula incrementos en el callback y registra la ruta objetivo. Falta auditar cómo se exponen a la interfaz todas las etapas, los fallos parciales y la persistencia.

#### Alternativas evaluadas

- Mantener el límite reduce el tamaño de la lista de objetivos y de la previsualización, pero obliga a dividir selecciones grandes. No limita el número de descendientes ni garantiza una duración máxima.
- Aumentarlo reduce la necesidad de lotes y puede incrementar el coste de normalización, previsualización y reconciliación. No existe una medición que justifique un nuevo valor.
- Sustituirlo por límites de recursos o complejidad permitiría considerar rutas, memoria y coste de preparación. Requiere definir presupuestos y medirlos en la plataforma objetivo.
- Eliminar el límite fijo permitiría selecciones mayores con revalidación, cancelación y reconciliación conservadas. Requiere comprobar el coste de normalización, la presentación de rutas y el manejo de resultados parciales con conjuntos grandes. La búsqueda de padres en normalize_selected_paths puede crecer cuadráticamente en el peor caso.

No se modificó el límite ni se midió el rendimiento de estas alternativas en RK3326.

#### Criterios de aceptación

- Mostrar retroalimentación inmediatamente después de confirmar una eliminación válida.
- Mantener el hilo principal SDL receptivo y actualizar visualmente el progreso.
- Evitar porcentajes ficticios o estimaciones engañosas.
- Diferenciar la eliminación física de la actualización del índice y la caché.
- No indicar que la operación ha finalizado mientras exista reconciliación pendiente.
- Impedir operaciones destructivas simultáneas incompatibles.
- Permitir cancelación únicamente en puntos seguros, sin prometer recuperar archivos eliminados.
- Reconciliar los cambios realizados incluso ante cancelaciones o errores parciales.
- Mostrar un resumen final con elementos eliminados, fallidos y pendientes.
- Limitar la frecuencia de actualización visual.
- Mantener compatibilidad con D-Pad y joystick.
- Mantener un rendimiento adecuado en RK3326 con 1 GB de RAM.
- Contemplar la futura internacionalización de los mensajes.

### RT-013 — Respuesta irregular de la navegación hacia el directorio padre después de vaciar un directorio

- **Componente** Analizador / Treemap / Navegación / Eliminación segura
- **Tipo** Defecto de comportamiento
- **Prioridad** Media
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Alpha 6** Caso automatizado Manual y sin worker pasa; validación Smart/Completo y física pendientes

#### Comportamiento observado

Después de eliminar todos los elementos de un directorio mediante RetroTree, la vista Mapa queda vacía. Al intentar regresar al directorio padre con B, la aplicación no responde inmediatamente. Es necesario pulsar B repetidamente hasta conseguir regresar.

#### Posibles causas

- Estado de foco inválido o inexistente después de eliminar todos los nodos visibles.
- Dependencia incorrecta de la navegación jerárquica respecto al elemento enfocado.
- Interferencia de la reconciliación asíncrona posterior a la eliminación.
- Estado de navegación o entrada sin actualizar correctamente.

Auditar la implementación antes de confirmar la causa.

#### Comportamiento esperado

La navegación al directorio padre debe funcionar aunque el directorio actual esté vacío o no tenga un nodo enfocado. Una sola pulsación de B debe regresar al nivel superior cuando no exista un diálogo modal u otra restricción operativa legítima.

#### Criterios de aceptación

- Permitir regresar desde directorios completamente vacíos.
- No depender de la existencia de un nodo enfocado.
- Contemplar directorios originalmente vacíos y directorios vaciados mediante RetroTree.
- Validar los modos Manual, Smart y Completo.
- Comprobar las vistas Mapa y Lista.
- Mantener la navegación coherente durante y después de la reconciliación asíncrona.
- Restaurar correctamente el foco en el directorio padre.
- Evitar saltos involuntarios de varios niveles.
- Mantener las garantías de seguridad de las operaciones destructivas.
- Evitar reescaneos adicionales para recuperar la navegación.


### RT-014 — Pérdida del contexto de navegación al regresar desde submenús

- **Componente** Analizador / Interfaz / Navegación de menús
- **Tipo** Defecto de usabilidad
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.5
- **Versión de resolución** Pendiente
- **Alpha 7** Objetivo propuesto
- **Beta 1** No bloqueante

#### Comportamiento observado

Al abrir un submenú desde otro menú, el menú anterior parece cerrarse y queda reemplazado por el submenú. Al pulsar B, se cierran los menús y se vuelve directamente a la vista principal del Analizador. El usuario debe abrir otra vez el menú original para continuar configurando opciones.

#### Propuesta de resolución

Evaluar una pila de navegación de menús o un mecanismo equivalente que conserve el contexto de procedencia de cada submenú. Al pulsar B, restaurar el menú anterior con su foco y posición de desplazamiento. Basta con conservar el estado necesario para restaurarlo.

Auditar la implementación antes de confirmar la causa o elegir una solución arquitectónica. Evaluar si el Manager presenta el mismo comportamiento y documentarlo si se confirma.

#### Criterios de aceptación

- Pulsar B desde un submenú devuelve al menú inmediatamente anterior.
- Pulsar B desde el menú raíz devuelve a la vista principal.
- Conservar el foco sobre la opción que abrió el submenú y restaurar el desplazamiento cuando corresponda.
- Admitir varios niveles de submenús sin saltos involuntarios por una sola pulsación.
- Diferenciar la navegación de menús de los diálogos de confirmación y las operaciones asíncronas.
- Cancelar cambios no confirmados cuando corresponda, conservando las configuraciones ya aplicadas.
- Mantener intactas las confirmaciones de operaciones destructivas.
- Evitar duplicaciones innecesarias de componentes y consumo adicional significativo de memoria.


### RT-015 — Ambigüedad del directorio objetivo en la acción «Reescanear directorio»

- **Componente** Analizador / Interfaz / Reescaneo contextual
- **Tipo** Defecto de usabilidad
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.6
- **Versión de resolución** Pendiente
- **Beta 1** No bloqueante

#### Comportamiento observado

Durante la validación física de RT-009 en XF40H, se creó un subdirectorio mediante SSH con RetroTree en modo Manual. Al ejecutar «Reescanear directorio» desde Lista, el nuevo subdirectorio no apareció en el índice.

Al regresar al directorio padre, enfocar la carpeta que contenía el nuevo subdirectorio y ejecutar de nuevo la acción, el contenido se actualizó correctamente.

La acción parece operar sobre la carpeta enfocada. La interfaz comunica de forma insuficiente la diferencia entre esa carpeta y el directorio que se está navegando, lo que puede interpretarse como un fallo del motor de indexación.

#### Propuesta de resolución

Evaluar dos acciones explícitas.

- **Reescanear directorio actual** reescanea el directorio en el que se está navegando, independientemente del elemento enfocado.
- **Reescanear directorio enfocado** reescanea el directorio real que tiene el foco.

Auditar el destino efectivo de la acción antes de confirmar la causa. Queda pendiente precisar las condiciones de disponibilidad de la segunda acción.

#### Diagnóstico por lectura de código — 27 de diciembre de 2026

En Mapa y Lista, Y construye el mismo menú contextual. «Reescanear directorio» aparece solo para un nodo real de tipo directorio y envía `Command::Verify(true)`. El comando usa la ruta relativa del nodo enfocado, que puede estar a varios niveles de profundidad en Mapa. Para un archivo real, el manejador calcula el padre, aunque el menú no ofrece la acción para archivos. Sin un nodo real enfocado, el manejador usa la ubicación actual; el menú tampoco ofrece esta acción para agrupaciones virtuales.

El worker recibe `Job::Update(ruta, true)` y la sesión recorre la rama de esa ruta. El comportamiento observado concuerda con ese alcance y con UI_SPEC.md. La etiqueta omite que el objetivo es el foco. No se identificó otro fallo funcional en este recorrido mediante la revisión estática. RT-009 trata la reconciliación posterior a eliminaciones y es independiente.

Se recomienda agrupar RT-015 con navegación y contexto en Alpha 7. Una Alpha 6.5 solo se justificaría si se decide adelantar una corrección pequeña de claridad. Renombrar la acción tiene bajo riesgo, pero mantiene la limitación para reescanear la ubicación actual. Añadir una acción explícita para la ubicación actual amplía las opciones y requiere revisar el menú y su comportamiento en grupos virtuales. Validar en Mapa y Lista con foco en carpeta, archivo y grupo, desde la raíz y subdirectorios, incluyendo contenido añadido externamente en modo Manual. Comprobar que solo se actualiza la rama indicada y que el foco se conserva al terminar o cancelar. No se ha implementado ni validado físicamente una solución.


### RT-016 — Recorridos profundos inesperados al iniciar en Smart

- **Componente** Analizador / Arranque / Smart / Verificación de caché
- **Tipo** Comportamiento en investigación
- **Prioridad** Media, provisional
- **Estado** En investigación
- **Detectado en** 0.1.0-alpha.6
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX
- **Versión objetivo** Sin asignar

#### Evidencia física

Durante el arranque en modo Smart se observó un recorrido de aproximadamente 58 000 elementos, con rutas profundas dentro de `ports`. Durante el recorrido aparecieron bezels y las operaciones de eliminación quedaron temporalmente deshabilitadas.

El comportamiento se reprodujo tras crear un único archivo vacío. Queda por determinar por qué ese cambio desencadena un recorrido de tal alcance y qué ramas se consideran incompletas.

#### Diagnóstico preliminar

La hipótesis inicial apunta al mecanismo de recuperación de ramas incompletas de Smart. Falta contrastarla con el estado del índice y los motivos de recorrido registrados durante el arranque. La evidencia disponible todavía no confirma un defecto, corrupción de caché ni una regresión de Alpha 6.

Esta incidencia es independiente de RT-015, que trata la ambigüedad del directorio objetivo del reescaneo contextual. La versión objetivo de RT-016 queda sin asignar hasta finalizar las pruebas diagnósticas.

#### Evidencia adicional de Alpha 6.5.4

El registro completo indica que la primera apertura aceptó la caché RTCACHE4/v2 de 76.314 nodos y comenzó Smart sin reconstrucción. Se registraron 862 reconciliaciones por cambio observable, 36 recuperaciones de ramas incompletas y 24 directorios nuevos. En 6.348 pares de identidad visibles el `st_dev` se mantuvo igual, mientras el valor de archivo cambió con 19 offsets distintos. 775 registros completos del log muestran cambios solo de identidad. La lista de metadatos está truncada tras 32 entradas en 84 registros, por lo que no se extrapola esa proporción a todos sus descendientes.

La evidencia hace probable que identidades de entrada exFAT dependientes de la sesión provoquen falsos cambios observables, pero la ejecución incluyó reinicio y actualización en la misma sesión. No permite distinguirlos. La caché fue aceptada y no se reconstruyó en esta captura. El registro confirma trabajo Smart extenso, pero el costo medido también incluye la instrumentación activada de Alpha 6.5.4.

#### Ensayos físicos que faltan

Separar cierre/reapertura sin reinicio, reinicio sin actualizar y actualización sin reinicio. Capturar identidad y metadata antes de abrir RetroTree y comparar el resultado de Smart con la traza activada y desactivada. La propuesta y cifras completas están en `docs/ALPHA_654_AUDIT.md`.

### RT-017 — Ports-aware Smart scanning

- **Componente** Analizador / Smart / Verificación de caché
- **Tipo** Propuesta de mejora funcional
- **Estado** Implementación local en Alpha 6.5; validación Linux ARM64 y física pendiente
- **Prioridad** Sin asignar
- **Versión objetivo** `0.1.0-alpha.6.5`

#### Contexto y evidencia

Los subdirectorios inmediatos de `/roms/ports/` suelen ser instalaciones completas con recursos, bibliotecas, dependencias y configuraciones en estructuras internas profundas. Normalmente se gestionan como unidades lógicas.

En pruebas físicas de Alpha 6 en XF40H se observaron recorridos profundos en instalaciones como PVZ Fusion, World of Goo y RetroTree Manager. Una prueba de recuperación de ramas incompletas registró 526 comprobaciones y aproximadamente 88,88 segundos de duración acumulada. Tras recuperar esas ramas, una modificación superficial equivalente en Ports requirió dos comprobaciones y 318 ms.

La evidencia justifica estudiar una política específica para Ports. No demuestra que el algoritmo actual de Smart sea defectuoso.

#### Comportamiento propuesto

- Aplicar la política inicialmente a `/roms/ports/` y `/roms2/ports/`, cuando existan.
- Tratar los subdirectorios inmediatos como paquetes o unidades lógicas durante las comprobaciones automáticas de Smart.
- Con «Deep scan in Ports» habilitado, realizar una indexación profunda en el primer escaneo sin caché válida y conservar el índice interno completo de cada instalación.
- Priorizar las comprobaciones superficiales de metadatos de cada paquete y evitar recorridos profundos automáticos innecesarios durante el arranque.
- Indexar completamente los paquetes nuevos y retirar del índice los paquetes eliminados.
- Realizar actualizaciones localizadas ante cambios observables.
- Mantener la navegación, visualización y selección de archivos internos, y permitir comprobaciones localizadas al navegar dentro de una instalación.

#### Consideración para la evaluación

Una comprobación superficial puede no detectar cambios internos que no alteren los metadatos observados del paquete. La política y sus límites de frescura quedan sujetos a evaluación.

#### Arquitectura propuesta de caché segmentada

Separar conceptualmente el índice persistente por raíz o volumen autorizado en dos componentes.

- **Índice principal** — Directorios y archivos convencionales de ROMs, archivos directamente en Ports y nodos agregados de las instalaciones. Conservar tamaños lógicos y físicos acumulados, metadatos, observaciones y estados de completitud necesarios para el mapa principal.
- **Índice secundario de Ports** — Descendientes detallados, metadatos individuales e información para navegación, visualización y comprobaciones localizadas. Persistencia independiente cuando el escaneo profundo esté habilitado.

#### Inicialización y carga asíncrona

- Cargar primero el índice principal y presentar el mapa tan pronto como esté disponible. Habilitar navegación e interacción desde ese momento.
- Si «Deep scan in Ports» está habilitado, cargar el índice secundario en segundo plano sin bloquear la interfaz.
- Integrar los detalles disponibles sin reiniciar la interfaz ni perder ubicación, selección o foco.
- Evaluar si una solicitud de explorar una instalación aún no disponible debe priorizar su carga o indexación.

#### Configuración desactivada

- Mantener únicamente la representación agregada persistente de las instalaciones.
- Evaluar la exploración interna bajo demanda mediante índices temporales o un mecanismo equivalente.
- Evaluar la eliminación segura de la caché detallada al desactivar la opción, sin afectar archivos reales de Ports.

#### Coherencia y seguridad por evaluar

- Evitar duplicar tamaños entre índices y garantizar la coherencia de los agregados con sus descendientes.
- Definir identidad, generación o revisión para detectar inconsistencias entre componentes y evaluar la recuperación ante interrupciones durante sus actualizaciones.
- Distinguir un índice secundario aún no cargado de una rama incompleta o corrupta.
- Mantener las garantías de revalidación y reconciliación de operaciones destructivas.
- Evitar copias completas innecesarias del índice en memoria y mantener la compatibilidad con múltiples raíces y volúmenes.
- Evaluar la compactación independiente de los diarios y diseñar una migración segura desde el formato de caché actual.

#### Objetivos de rendimiento y medición

El objetivo es que habilitar el escaneo profundo de Ports no aumente significativamente el tiempo hasta el primer mapa visible. Medir por separado el tiempo de carga del índice principal, el tiempo hasta el primer mapa visible, el tiempo de carga del índice secundario, la RAM durante la carga concurrente, el tamaño de ambas cachés, la latencia de navegación durante la carga secundaria y el coste de reconciliación y compactación.

#### Advertencia de configuración propuesta

La advertencia de «Deep scan in Ports» deberá indicar el posible mayor consumo de RAM, almacenamiento y tiempo de procesamiento en segundo plano. No se establecerá una penalización fija de inicialización sin mediciones.

Alpha 6.5 implementa agregados por instalación en el índice principal y segmentos detallados secundarios opt-in. La entrada a una instalación desde Smart fuerza un escaneo de esa instalación, ya que el sello de la raíz inmediata no demuestra que los descendientes profundos sigan iguales. La caché cambia deliberadamente de RTCACHE3 a RTCACHE4 y la primera apertura regenera el índice completo, con preferencias separadas. Los detalles de diseño y validación están en `docs/CACHE_STARTUP_DIAGNOSTIC.md`. La prueba física, el consumo de RAM en el caso real y la validación ARM64 siguen pendientes. La incidencia RT-016 sobre los recorridos profundos iniciales no se da por resuelta ni se atribuye una causa raíz nueva sin las trazas de hardware.

### RT-018 — Tamaños incorrectos después de explorar Ports

- **Componente** Analizador / Índice / Agregados / Mapa y Lista
- **Prioridad** Crítica, propuesta
- **Estado** Abierto; Alpha 6.5.3 añade instrumentación de diagnóstico, sin corrección funcional del agregado
- **Detectado en** `0.1.0-alpha.6.5` (`4df4fe9`)
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX 20260809
- **Versión diagnóstica candidata** `0.1.0-alpha.6.5.4`

**Observado y reproducción** — En XF40H, con Deep Ports OFF, una instalación ficticia con subdirectorios de 4 y 8 MiB se detectó mediante Smart. Después de añadir un archivo directo de 16 MiB, Lista mostró 0 B y la instalación no aparecía en Mapa. Al entrar, mostró 16 MiB y los subdirectorios 0 B; al navegar por estos, el agregado llegó a 28 MiB. El total físico informado fue 29056 KiB. No se midió el agregado justo después de la primera detección de 12 MiB. Con Deep Ports ON, el total de 28 MiB apareció sin navegar.

**Esperado** — Explorar y regresar conserva los tamaños lógicos y físicos del índice, sin alterar agregados ajenos.

**Hallazgo de fixtures** — Si los sellos de `/roms` y `/roms/ports` cambiaron, Smart llegó a la instalación, publicó transitoriamente 16 MiB incompletos y reconcilió sus dos subdirectorios hasta 28 MiB completos. Si solo cambió un archivo dentro de la instalación y los antecesores conservaron sus sellos, Smart comprobó solo la raíz, mantuvo el agregado cacheado de 12 MiB y no escribió journal. Abrir la instalación detectó luego el cambio y el detalle llegó a 28 MiB. Esto demuestra un límite de detección superficial, pero no reproduce el valor físico de 0 B ni explica qué snapshots se mostraron en hardware.

**Hipótesis pendientes** — El valor 0 B puede corresponder a una etapa intermedia, una diferencia entre snapshot y sesión, o a otra ruta de invalidación/persistencia aún no capturada. No se confirma corrupción del journal ni se atribuye el problema a la compactación. `RETROTREE_SMART_TRACE=1` en Alpha 6.5.3 registra ruta, campo de metadata y valores que disparan cambios, transición de agregado, encolación/finalización, snapshots y persistencia/recuperación. Comparar con RT-019 y RT-021.

**Diagnóstico Alpha 6.5.4** — Se amplía la instrumentación para registrar tamaños/generaciones de agregados y la identidad de snapshots, el índice compuesto de Ports y su descarte. La causa del valor 0 B sigue abierta hasta revisar una traza física correlacionada con la interfaz.

**Evidencia física Alpha 6.5.4** — En el registro completo no aparece ningún evento `aggregate_invalidated`; esta captura no confirma que se haya ejecutado la ruta que elimina una generación agregada y pone sus tamaños a cero. El patrón de identidades cambiantes sí está presente, pero no basta para atribuirle el 0 B observado. La incidencia permanece abierta.

**Fixture diagnóstica ampliada** — Una prueba de índice que mantiene igual tipo y `modified_ns` y cambia solo la identidad de una instalación con agregado reproduce que la implementación actual la marca incompleta, retira su generación y pone logical/allocated en cero. Esto confirma un mecanismo de código capaz de producir un 0 B provisional. No establece que ese mecanismo haya ocurrido físicamente, ya que la traza XF40H no contiene `aggregate_invalidated`. Otra fixture confirma que un cambio real del tamaño de un archivo se aplica al nodo y a sus ancestros. `aggregate_generation=None` es normal en ramas detalladas y carpetas ordinarias, así que el valor por sí solo no prueba daño; su significado depende de si los descendientes fueron agregados intencionalmente.

**Política pendiente** — No usar offsets de `st_ino`. La propuesta separa identidad fiable por capacidad probada, identidad temporal del montaje, identidad de caché de sesión anterior e identidad desconocida. Un token O(1) por raíz debe detectar cambio de sesión y remount, y la identidad histórica nunca autoriza borrado. Conservar un tamaño visible después de invalidarlo requeriría estado provisional explícito, etiqueta de obsolescencia y persistencia versionada. No se debe presentar provisional como exacto ni usarlo en preview destructivo. Sin cambio funcional todavía.

**Implementación Alpha 6.5.5** — La ruta de identidad exclusiva ahora tiene un tratamiento limitado para entradas históricas en un filesystem clasificado como volátil. Deben coincidir el volumen y `modified_ns`, y la entrada debe seguir siendo un directorio. El ID observado se actualiza sin invalidar el agregado conocido. La misma regla se aplica al replay de cambios de listing y a segmentos de Ports que coincidan en ámbito, ruta, generación y sello. El contexto es transitorio y no cambia RTCACHE4/v2. Esto corrige una causa de código capaz de producir el estado 0 B cuando se demuestra que el cambio fue solo de identidad histórica. No demuestra que esa causa explique la captura física de Alpha 6.5.4, que no registró `aggregate_invalidated`. RT-018 sigue abierta hasta repetir E/F en XF40H.

**Criterios de aceptación** — Comparar tamaños antes y después de entrar y salir de instalaciones, en Mapa y Lista, contra el índice y un fixture conocido. Verificar agregados de ancestros y repetir tras recargar la caché en XF40H.

### RT-019 — Pérdida inesperada de completitud tras explorar Ports

- **Componente** Analizador / Índice / Completitud / Smart
- **Prioridad** Crítica, propuesta
- **Estado** Abierto; mitigación para entradas no recorribles implementada, pero las recuperaciones masivas recurrentes siguen pendientes de diagnóstico físico
- **Detectado en** `0.1.0-alpha.6.5` (`4df4fe9`)
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX 20260809
- **Versión diagnóstica candidata** `0.1.0-alpha.6.5.4`

**Observado y reproducción** — Después de un escaneo inicial completo, explorar Ports provoca indicadores `!` en numerosos directorios, estado «Incompleto» y nuevos escaneos profundos. Se reproduce con el escaneo profundo de Ports desactivado. Activarlo parece mejorar inicialmente la situación, aunque persisten anomalías.

**Esperado** — Una instalación agregada intencionalmente conserva su estado definido y no se interpreta como una rama incompleta que requiera recuperación.

**Hallazgo de código** — `Boundary` y `Unknown` son marcados incompletos por el escáner porque su contenido no se puede contabilizar con seguridad. Durante Smart, si la lista inmediata no había cambiado, la recuperación intentaba aplicar esa misma lista como una actualización ordinaria. `refresh_listing` rechaza esos tipos y podía abortar la verificación, dejando la rama incompleta y obligando a repetir la recuperación en el siguiente arranque. Alpha 6.5.1 conserva el estado incompleto para esas entradas estables, registra el motivo y continúa con subdirectorios que sí sean recuperables. La agregación por sí sola no marca incompleto un nodo agregado.

**Pendiente** — No se dispone de una fixture Windows que reproduzca un punto de montaje Linux real. Verificar en XF40H si las rutas de `ports`, `bezels` y las demás ramas que mostraban `!` contienen `Boundary`, `Unknown`, errores de acceso u otra causa. El fix evita reintentos inválidos, pero no declara completa una rama con contenido no recorrible.

**Diagnóstico Alpha 6.5.3** — La traza registra por ruta el motivo y duración de cada comprobación, el estado de completitud antes y después, las ramas encoladas y finalizadas, los snapshots publicados, la recuperación del journal y la compactación. Las recuperaciones masivas recurrentes siguen abiertas. Compactar la caché no es una corrección confirmada.

**Diagnóstico Alpha 6.5.4** — `RETROTREE_SMART_TRACE=1` añade cada transición observada de completo a incompleto con ruta, razón y operación. También registra revisiones e identidades de snapshots al publicarse y aplicarse, el estado de ramas hermanas antes y después de componer y descartar la vista Ports, y estados de completitud tras journal, recuperación y consolidación. Así se puede distinguir entre el índice persistente, la vista compuesta y el estado que la escena tomó para renderizar. La traza física se revisó, pero no permite asignar una causa raíz única.

**Actualización con evidencia física Alpha 6.5.4** — La traza ya se revisó. Antes de que el worker Smart comenzara, el índice persistido contenía 134 nodos incompletos. Las ramas `gba`, `n64`, `nds`, `gbc` y `bezels` ya aparecen en esa instantánea. Al agregar el índice, `Index::aggregate` propagó la incompletitud de descendientes a sus ancestros; los nodos de ancestro conservaban `own_complete=true`. Por tanto, en esa ejecución los indicadores de esas ramas no fueron creados por entrar y salir de Ports. La caché parcial posterior conserva 128 nodos con `own_complete=false` y 133 incompletos contando ancestros derivados. No se atribuye la causa histórica de esos 128 estados a un error concreto, porque la caché no conserva motivo por nodo y el registro previo a esa base no está disponible.

**Implementación Alpha 6.5.5** — Los cambios de identidad histórica exclusivamente volátiles dejan de invalidar una rama que antes estaba completa. Una rama incompleta sigue incompleta, y no se inventan motivos históricos. Se añadieron niveles Smart e Integrity separados para distinguir invalidación nueva, estado persistido y publicación de snapshots. La causa de los estados históricos de XF40H permanece sin determinar. RT-019 no se considera corregida físicamente.

La traza también registra que el worker fue cancelado después de 918 actualizaciones persistidas. La reapertura reprodujo esos registros y la compactación acabó con journal vacío sin declarar completas las ramas pendientes. Esto acredita persistencia del progreso comprometido en esta ejecución, no una cola exacta de trabajo pendiente. Los detalles están en `docs/ALPHA_654_AUDIT.md`.

**Criterios de aceptación** — Comprobar estados antes y después de explorar Ports con la opción activa e inactiva. Smart debe recuperar ramas realmente incompletas y conservar completas las válidas sin recorridos innecesarios. Validar tras reiniciar en XF40H.

### RT-020 — Aparente pérdida o rechazo de caché al arrancar

- **Componente** Analizador / Caché / Identidad / Arranque
- **Prioridad** Crítica, propuesta
- **Estado** Abierto; esta captura aceptó la caché y no confirmó pérdida física
- **Detectado en** `0.1.0-alpha.6.5` (`4df4fe9`)
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX 20260809
- **Versión diagnóstica revisada** `0.1.0-alpha.6.5.4`

**Observado y reproducción** — En algunos arranques se muestran 0 B y aparentemente no se reutiliza el índice anterior. Tras cerrar, la inspección por SSH confirmó la caché principal `rt-2a2c1f51f5806129.rtc` de unos 2,6 MiB y `ports/` de unos 4,0 MiB con 22 segmentos, unos 6,6 MiB en total. Se informaron 6,3 GiB libres en `/storage` y 4,1 GiB en `/roms`. No había procesos de RetroTree activos. Un archivo de bloqueo de 0 B está presente y por sí solo no demuestra un defecto. La frecuencia exacta del fallo sigue pendiente.

**Esperado** — Una caché válida se reutiliza y su tamaño se comunica correctamente. Un rechazo debe indicar el motivo y preservar los datos cuando corresponda.

**Hallazgo de código** — El tamaño de caché que muestra el estado procede de `Session.disk_bytes` y representa el archivo principal, no la suma de los segmentos secundarios. La evidencia SSH confirma que la caché física existía después de cerrar, pero no explica por qué se vio `0 B` en determinados arranques. Un error de apertura se devuelve al worker con su texto concreto. Alpha 6.5.1 añade recuperación local ante segmentos secundarios truncados o con checksum/datos inválidos, sin invalidar la base principal.

**Pendiente** — La pérdida física de caché sigue sin confirmarse. Capturar el mensaje y el log del arranque exacto que muestre `0 B`, y comparar el archivo principal, sus bytes, el origen `Cache`/`Scan` y los segmentos al cerrar.

**Evidencia Alpha 6.5.4** — La primera apertura aceptó RTCACHE4/v2, 76.314 nodos, journal vacío e identidad de ámbito coincidente. Después se persistieron 918 registros. Una segunda apertura aceptó la base más esos registros, con 87.804 nodos; la compactación produjo una base íntegra de 6.533.592 B y journal vacío. Esta ejecución no respalda la hipótesis de que Alpha 6.5.4 haya rechazado o eliminado la caché. Tampoco explica la pantalla de 0 B de otras ejecuciones. El patrón de cambios de identidad puede explicar reconciliaciones, pero no demuestra una invalidación de caché.

**Criterios de aceptación** — Registrar el resultado y motivo de carga, contrastar tamaños físicos y mostrados, y repetir cierres y arranques con caché válida en XF40H. Verificar rechazo seguro ante segmentos inválidos usando fixtures.

### RT-021 — Contenido de instalaciones de Ports no disponible

- **Componente** Analizador / Ports / Carga de segmentos / Mapa y Lista
- **Prioridad** Alta, propuesta
- **Estado** Corregido en pruebas automatizadas; validación física pendiente
- **Detectado en** `0.1.0-alpha.6.5` (`4df4fe9`)
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX 20260809
- **Versión correctiva candidata** `0.1.0-alpha.6.5.1`

**Observado y reproducción** — Con el escaneo profundo habilitado, abrir una instalación como `pokemonanil` inicia una carga o escaneo. Al terminar, Mapa muestra «Sin bloques visibles» y Lista permanece vacía. Hay segmentos en disco, sin confirmación de que se carguen o utilicen correctamente.

**Esperado** — Mostrar los descendientes de la instalación al completar la carga y permitir explorarlos.

**Causa confirmada** — `App::index_snapshot()` prefería `Session.index`, el índice principal que contiene los agregados, incluso después de que el worker hubiese entregado el índice compuesto con descendientes detallados. La navegación cambiaba al directorio de la instalación, pero Treemap y Lista seguían leyendo el índice agregado sin hijos. Alpha 6.5.1 usa primero la vista activa y deja el índice de la sesión como respaldo. También trata un segmento secundario corrupto como caché descartable de esa instalación y vuelve a escanearla, conservando el índice principal válido.

**Criterios de aceptación** — Abrir instalaciones con detalles persistidos y recién indexados, verificar contenido y tamaños en ambas vistas y repetir en XF40H. Diferenciar carga pendiente, error y directorio realmente vacío.

### RT-022 — Pérdida de contexto de navegación tras cargar Ports

- **Componente** Analizador / Navegación / Carga de Ports
- **Prioridad** Alta, propuesta
- **Estado** Corregido en pruebas automatizadas; validación física pendiente
- **Detectado en** `0.1.0-alpha.6.5` (`4df4fe9`)
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX 20260809
- **Versión correctiva candidata** `0.1.0-alpha.6.5.1`

**Observado y reproducción** — En XF40H, entrar en `/roms/ports` y pulsar B sin abrir una instalación regresa a `/roms`. Si se abre `pokemonanil`, al terminar la carga Mapa y Lista quedan vacíos y B abre el menú principal. Si se cancela la carga, B también abre el menú principal. El usuario queda atrapado en el contexto de Ports.

**Esperado** — B regresa al directorio padre desde una instalación después de completar o cancelar la carga, con una sola pulsación cuando no haya un diálogo activo.

**Causa confirmada para cancelación** — `start(Job::LoadPortsDetails)` no guardaba `Browser` checkpoint. Al recibir el resultado cancelado, `poll()` reconciliaba contra el índice principal y borraba el historial. La siguiente pulsación B no encontraba padre y abría el menú. Alpha 6.5.1 conserva y restaura el checkpoint a través de la carga, cancelación y error. La vista activa incorrecta de RT-021 era una causa aparte del contenido vacío tras una carga correcta.

**Criterios de aceptación** — Comparar el control sin abrir instalaciones con carga completada, cancelada y fallida. Verificar retorno y foco en Mapa y Lista, incluidos varios niveles, y repetir físicamente en XF40H.

### RT-023 — Repetición involuntaria de navegación en Ports

- **Componente** Analizador / Entrada / Navegación / Treemap
- **Prioridad** Alta, propuesta
- **Estado** Abierto, causa raíz desconocida
- **Detectado en** `0.1.0-alpha.6.5` (`4df4fe9`)
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX 20260809
- **Versión correctiva candidata anterior** `0.1.0-alpha.6.5.1`; el síntoma persiste
- **Versión de resolución** Sin asignar
- **Versión afectada confirmada** `0.1.0-alpha.6.5.3`

**Observado y reproducción** — Al entrar en Ports se observa un movimiento equivalente a pulsar repetidamente derecha durante un periodo prolongado. Faltan trazas de entrada y una secuencia mínima aislada.

**Esperado** — El foco responde solo a entradas reales y a la repetición prevista mientras se mantiene la dirección.

**Hipótesis pendientes** — Eventos acumulados, repetición del D-pad o stick, reconstrucción del treemap, actualizaciones asíncronas, cambios de foco o bloqueos del hilo principal. La causa sigue sin confirmar. Alpha 6.5.1 añade trazas opcionales de transiciones D-Pad/stick y repeticiones programadas; no cambia umbrales ni semántica de repetición.

**Criterios de aceptación** — Trazar eventos, foco y tiempos al entrar en Ports durante y después de la carga. Verificar pulsaciones breves, sostenidas y liberación en D-pad y stick, sin desplazamientos adicionales, y validar en XF40H.

#### Actualización física en Alpha 6.5.3

En XF40H con RK3326 y ROCKNIX/AURKNIX, al pulsar A o B para entrar o salir de un directorio aparece intermitentemente un movimiento direccional sostenido sin mantener ningún control direccional. Se detiene al realizar otra entrada del controlador. La dirección puede variar entre incidentes.

| Contexto | Dirección predominante | Dirección ocasional |
|---|---|---|
| Treemap | Derecha | Izquierda |
| Lista | Arriba | Abajo |
| Menús | Arriba | Abajo |

**Esperado** — A y B ejecutan únicamente su acción, sin activar movimiento ni repetición direccional involuntaria.

**Hipótesis pendientes** — Estado residual de repetición automática, eventos de liberación no procesados, interacción entre entradas digitales y analógicas, reutilización de estados durante transiciones y relación con cargas asíncronas o publicación de snapshots. El usuario considera improbable el drift físico por la variación de dirección, la asociación con A/B y la detención tras otra entrada. No se ha descartado instrumentalmente.

**Impacto** — Pérdida temporal de control, desplazamiento de foco y dificultad para seleccionar archivos o directorios. Existe riesgo potencial de seleccionar un elemento distinto antes de una operación destructiva. No se han reportado eliminaciones accidentales causadas por este defecto.

**Validación pendiente** — Reproducir transiciones A/B en Treemap, Lista y menús, con y sin cargas concurrentes. Comprobar que no aparece repetición tras liberar los controles. Mantener abierta la incidencia hasta contrastar la evidencia y validar físicamente el comportamiento.

### RT-024 — Crash al renderizar nodos del índice detallado de Ports

- **Componente** Analizador / Ports / NodeId / Mapa y Lista
- **Prioridad** Crítica, bloqueante
- **Estado** Causa confirmada y corrección en candidata `0.1.0-alpha.6.5.2`; validación Linux ARM64 y física pendiente
- **Detectado en** `0.1.0-alpha.6.5.1`
- **Dispositivo** XF40H, RK3326, ARM64, ROCKNIX/AURKNIX 20260809
- **Commits de referencia de Alpha 6.5.1** `7e515bf`, `c83f212`, `de94866`, `32be289`

**Evidencia física** — Dos crashes con caché antigua y caché regenerada. El primero reportó `Index::relative_path`, longitud `25287`, ID `25288`. El segundo reportó longitud `18769`, ID `18785`. Ambos backtraces continúan por `App::draw`, `gui::run` y `main`. Regenerar la caché no evita la incidencia.

**Causa confirmada** — Los IDs son slots locales de un `Index`. El foco dentro del detalle de Ports procede del índice compuesto (`view_index`), pero dos comprobaciones de marcas en `App::draw` reconstruían la ruta usando `Session.index`, el índice principal agregado. Un ID de un segmento puede exceder la longitud principal o, si cae dentro de ella, señalar otro nodo. Por eso las dos observaciones de límites distintos son compatibles con una mezcla de contextos, no con corrupción necesaria de la caché.

**Riesgo relacionado confirmado en código** — `Browser::Checkpoint` conservaba IDs numéricos de grupos virtuales e historial al cambiar snapshots. Las actualizaciones pueden reciclar slots y la compactación puede renumerarlos. Un ID todavía dentro de rango podría entonces resolver otro elemento. La candidata conserva rutas en checkpoints, vuelve a resolverlas en el nuevo snapshot y descarta foco/grupos que ya no pertenecen al contexto. Los worker snapshots se procesan en secuencia única y se revalidan al aplicarse.

**Corrección candidata** — `App::draw` usa el snapshot activo para marcas y foco. `Index::relative_path` devuelve ausencia ante IDs fuera de rango, cadenas de ancestros inválidas o ciclos. La carga del árbol valida enlaces padre-hijo. Las previsualizaciones destructivas comprueban la estructura completa y verifican que ID y ruta objetivo coincidan. El backend de eliminación y sus comprobaciones de identidad, ubicación y volumen no se relajan.

**Tamaños observados** — En hardware también se reportaron un tamaño temporal menor de `ports` y diferencias inesperadas entre instalaciones. El cruce de IDs explica el crash y estados de selección/foco mal atribuidos, pero no cambia los cálculos de tamaños del índice. Una fixture completa de escaneo, persistencia, reapertura, Smart y detalles verifica tamaños lógicos/físicos, completitud y estructura para dos instalaciones y conserva sus agregados. La discrepancia de tamaños física no se declara resuelta porque no se aportaron valores por ruta ni traza comparativa. Una verificación superficial puede invalidar temporalmente el agregado de una instalación cuya marca cambió mientras se reconstruye esa rama; hace falta una captura que distinga ese estado transitorio de un agregado persistido incorrecto.

**Criterios de aceptación** — Probar navegación normal y Ports en Mapa/Lista, snapshots principales/compuestos, Smart/Manual/Complete, carga/cancelación/error, IDs dentro y fuera de rango tras sustitución, rutas e identidades de borrado, y caché tras cierre/reapertura. Comparar tamaños con `du`/`stat` o equivalente en XF40H antes y después de Smart, incluyendo cada instalación implicada. No promover Alpha 6.5.2 a estabilizada hasta repetir en XF40H.

**Cierre de RT-018–RT-023** — RT-021 y RT-022 tienen correcciones reproducidas en fixtures automatizados, pendientes de validación física. RT-019 tiene mitigación para listas estables con entradas no recorribles, también pendiente de XF40H. RT-018, RT-020 y RT-023 siguen abiertas. Las pruebas automatizadas por sí solas no certifican las incidencias en hardware.

## Historial de incidencias resueltas

- RT-001 — Alpha 4 agrega el atajo START + SELECT con cierre seguro y evita despachar las acciones individuales al formar la combinación. Pruebas automáticas cubren ambos órdenes y el mapeo SDL Start/Back. Validación física pendiente.
- RT-002 — Alpha 4 agrupa los modos en un submenú con modo activo neutral, descripciones breves y preferencia persistente. El modo seleccionado conserva sus reglas de operación. Validación visual y física pendiente.
- RT-003 — Alpha 4 expone entradas completas de tamaño cero mediante «Elementos vacíos (N)», como grupo virtual sin tamaño ni porcentaje asignado. La lista permite acceder a los elementos y el grupo no ofrece selección ni borrado directo. Validación en dispositivo pendiente.



\n
