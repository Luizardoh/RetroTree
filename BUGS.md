# RetroTree — Registro de incidencias pendientes

Este documento registra defectos, problemas de usabilidad y pequeñas mejoras detectadas durante las pruebas. Complementa CHANGELOG.md, PROGRESS.md y ROADMAP.md.

## Estados

- Pendiente — registrada, sin corrección implementada.
- En investigación — se está comprobando la causa o el comportamiento.
- Corregida — corrección implementada con evidencia técnica. Si requiere prueba física, permanece en este estado hasta validarla.
- Validada — criterios de aceptación comprobados, incluida la validación física cuando corresponda.

Conservar las incidencias corregidas y validadas en el historial. Registrar la versión de resolución y la evidencia de validación al avanzar de estado.

## Incidencias pendientes

### RT-001 — Ausencia del atajo START + SELECT para salir

- **Componente** Analizador
- **Tipo** Defecto funcional de compatibilidad
- **Prioridad** Baja
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.2
- **Versión de resolución** Pendiente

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
- **Estado** Pendiente
- **Detectado en** 0.1.0-alpha.2
- **Versión de resolución** Pendiente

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

## Historial de incidencias resueltas

Todavía no hay incidencias registradas en esta sección.


