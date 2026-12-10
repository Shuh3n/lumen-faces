# Acerca de Lumen Faces

Guía para participantes, familias y organizadores. English version: [ABOUT.md](ABOUT.md).

Este documento explica qué es Lumen Faces, para qué sirve, cómo funciona y qué hace (y qué no hace) con las fotos y las caras de las personas. Cada afirmación sobre el programa se verificó contra su código y su configuración. Cuando algo no se puede garantizar, se dice así.

## Contenido

1. [Qué es Lumen Faces](#1-qué-es-lumen-faces)
2. [Para quién es y cómo se usa en un campamento](#2-para-quién-es-y-cómo-se-usa-en-un-campamento)
3. [Cómo funciona, en palabras sencillas](#3-cómo-funciona-en-palabras-sencillas)
4. [Privacidad y seguridad](#4-privacidad-y-seguridad)
5. [Buenas prácticas para organizadores](#5-buenas-prácticas-para-organizadores)
6. [Limitaciones](#6-limitaciones)
7. [Avisos legales](#7-avisos-legales)
8. [Preguntas frecuentes](#8-preguntas-frecuentes)
9. [Contacto y solicitudes sobre datos personales](#9-contacto-y-solicitudes-sobre-datos-personales)

---

## 1. Qué es Lumen Faces

Lumen Faces es un programa gratuito y de código abierto para computadores con Windows 10 u 11. Ayuda a una organización a ordenar las fotos de un evento por persona: quien organiza carga unas pocas fotos de referencia de cada participante, el programa busca a esa persona en todas las fotos del evento y prepara una carpeta, un collage o un archivo zip por persona para compartir.

Funciona completamente en el computador del organizador, sin conexión a internet por defecto, sin cuentas y sin servicios en la nube. La única conexión que puede hacer es una búsqueda opcional de nuevas versiones, que solo ocurre si la persona lo acepta (ver [4.1](#41-sin-conexión-sin-cuentas-sin-telemetría)).

## 2. Para quién es y cómo se usa en un campamento

Está pensado para organizadores de campamentos, retiros, grupos juveniles y eventos similares, que toman muchas fotos y quieren entregar a cada familia las fotos de su hijo o hija sin revisarlas una por una. No requiere conocimientos técnicos: la pantalla principal tiene tres pasos (Personas, Fotos, Resultados), más una pantalla para compartir.

Flujo típico:

| Paso | Qué ocurre | Quién lo hace |
|---|---|---|
| 1. Autorización | Antes del evento, cada participante (o su madre, padre o tutor, si es menor de edad) autoriza por escrito el uso de reconocimiento facial. Ver [sección 5](#5-buenas-prácticas-para-organizadores). | Organización |
| 2. Fotos de referencia | Se toman de 3 a 5 fotos claras de cada persona, una carpeta por persona, con un número y el nombre (por ejemplo `001_Ana_Perez`). | Organización |
| 3. Crear el proyecto | Al crear un proyecto, el programa pide confirmar que todas las personas aceptaron el reconocimiento por su cara, no solo ser fotografiadas, y que en el caso de menores aceptó su madre, padre o tutor. | Organizador |
| 4. Personas | Se elige la carpeta de personas. El programa lee las fotos de referencia y avisa si en alguna no se ve una cara, se ven varias o la foto no sirve. | Organizador |
| 5. Fotos | Se eligen las carpetas con las fotos del evento y se presiona "Buscar personas en las fotos". Se puede pausar o cerrar el programa y continuar después. | Organizador |
| 6. Revisión | Las caras de las que el programa no está seguro se muestran una a una: se confirma, se elige a otra persona, se dice que no es nadie de la lista, o se omite. Hay opción de deshacer. | Organizador |
| 7. Resultados | Se ve a cada persona con sus fotos y se pueden quitar las que no corresponden. Si una cara desconocida aparece en 3 o más fotos, el programa la agrupa como "Persona A", "Persona B", etc., y se le puede poner nombre. | Organizador |
| 8. Compartir | Se exporta una carpeta, un collage o un zip por persona (opcionalmente dividido en archivos de 25 MB). Cada persona o familia recibe solo lo suyo. | Organizador |
| 9. Cierre | Al terminar el evento se borran los datos de las caras (ver [sección 4.5](#45-cómo-borrar-los-datos)). | Organizador |

Nota: una foto en la que aparecen varias personas se exporta a la carpeta de cada una de ellas. Por eso, al compartir una carpeta se comparten también las demás personas que salen en esas fotos.

## 3. Cómo funciona, en palabras sencillas

1. **Detectar.** El programa recorre cada foto y localiza las caras. Usa un modelo llamado YuNet.
2. **Convertir la cara en una "firma" numérica.** Para cada cara, un segundo modelo (AuraFace) produce una lista de 512 números llamada *embedding*. Es una firma matemática de los rasgos de esa cara.
3. **Comparar.** La firma de cada cara de las fotos del evento se compara con las firmas de las fotos de referencia de cada persona. El resultado es una puntuación de parecido entre 0 y 1 (similitud coseno). Para cada persona se usa la mejor puntuación entre todas sus fotos de referencia.
4. **Decidir con umbrales.** Con los valores predeterminados:
   - Si la mejor puntuación es de 0,45 o más, y supera a la siguiente persona por al menos 0,06, y la cara tiene suficiente calidad: se asigna automáticamente.
   - Si está entre 0,30 y 0,45, o la diferencia con otra persona es pequeña, o la cara es pequeña (menos de unos 40 píxeles): pasa a **revisión humana**.
   - Si es menor de 0,30: queda como desconocida.
5. **Revisión humana.** Una persona confirma o corrige los casos dudosos. Solo se exportan las fotos asignadas automáticamente o confirmadas; las dudosas, desconocidas o rechazadas no se exportan.

Esos umbrales son valores iniciales, no medidos con un gran conjunto de fotos. La pantalla de opciones avanzadas permite ajustarlos, y el programa sugiere ajustes cuando hay al menos 20 respuestas de revisión.

**Una firma (embedding) no es una foto.** Es una lista de números que no puede convertirse de nuevo en una imagen con este programa. Aun así, es un dato biométrico: sirve para reconocer a una persona dentro del mismo sistema, y por eso se trata con el mismo cuidado que una foto (ver secciones 4 y 7).

**Los modelos vienen ya entrenados.** Lumen Faces solo ejecuta modelos preexistentes (inferencia). El programa no contiene ningún código de entrenamiento ni de ajuste fino de modelos, y no modifica los archivos de los modelos. Las fotos de las personas no se usan para entrenar ni mejorar ninguna inteligencia artificial.

Los modelos y el motor que los ejecuta:

| Componente | Función | Licencia |
|---|---|---|
| YuNet (2023mar) | Detección de caras | MIT |
| AuraFace-v1 (glintr100), convertido a FP16 | Reconocimiento (la firma numérica) | Apache-2.0 |
| ONNX Runtime 1.31 | Ejecuta los modelos | MIT |
| DirectML 1.15.4 (`DirectML.dll`) | Permite usar la tarjeta gráfica | Licencia de Microsoft (propietaria, redistribuible) |

Si el computador tiene tarjeta gráfica compatible, el programa la usa (DirectML); si no, usa el procesador. Hay también una opción para elegir manualmente, y el "modo de bajo consumo" ("Mantener la computadora fluida" en Opciones avanzadas), que usa la mitad de los hilos de trabajo para que el computador siga siendo usable mientras procesa, a costa de tardar más.

## 4. Privacidad y seguridad

### 4.1 Sin conexión, sin cuentas, sin telemetría

Esto es lo que se verificó en el código:

- La política de seguridad de la ventana (CSP) en `src-tauri/tauri.conf.json` bloquea toda conexión de la ventana a sitios externos: solo permite la comunicación interna entre la interfaz y el programa. Los permisos de la ventana (`src-tauri/capabilities/default.json`) incluyen únicamente la comunicación interna, el selector de carpetas y el diálogo de guardar; no hay permiso de red ni de acceso libre a archivos.
- La única petición de red que puede hacer el programa en funcionamiento es la búsqueda opcional de nuevas versiones. La primera vez que se abre, el programa pregunta si puede buscar nuevas versiones; no se pide nada hasta que la respuesta sea sí, y se puede cambiar en cualquier momento en Configuración. La petición la hace el propio programa (no la ventana), es una sola lectura de la información de la última versión publicada en GitHub (el número de versión y las notas) y no envía fotos, caras, nombres, rutas ni datos del proyecto. Si falla por cualquier motivo (sin internet, tiempo agotado), no se muestra nada. Su código está en `src-tauri/src/service/update.rs`.
- El motor de ONNX Runtime se inicia con la telemetría desactivada (`with_telemetry(false)`).
- No hay actualizador automático: el programa nunca descarga ni instala nada por sí solo. Cuando existe una versión más reciente solo lo avisa, y su botón abre la página de descarga en el navegador. No hay cuentas ni analítica.
- El informe de ayuda opcional (Configuración → Ayuda) se guarda como un archivo zip que la persona envía por su cuenta; contiene conteos, versiones y razones de error, y no fotos, nombres, rutas ni caras.

Lo que el programa **no puede garantizar** es el comportamiento interno de componentes de Microsoft que no son de código abierto, como `DirectML.dll` y el componente WebView2 de Windows. La licencia de DirectML, incluida en el repositorio, indica en general que el software de Microsoft "puede" recopilar datos y remite a la documentación de Microsoft. No se encontró en el código de Lumen Faces ninguna llamada que envíe datos, y no se tiene evidencia de que lo hagan en este uso, pero no es posible auditarlos. Si se requiere una garantía adicional, se recomienda usar el programa en un computador sin conexión a internet, o bloquear su acceso a la red con el Firewall de Windows.

Un matiz sobre la instalación: el instalador incluye un pequeño asistente de WebView2, que Windows 11 ya trae. En un computador que no lo tenga, ese asistente puede necesitar conexión para instalarlo. Es parte del instalador, no del programa en funcionamiento.

### 4.2 Qué se guarda

Todo se guarda en la **carpeta del proyecto** (por ejemplo `Campamento2026.lumen`), en el lugar que elija el organizador:

| Qué | Dónde | Detalle |
|---|---|---|
| Nombres de las personas | Base de datos del proyecto (`project.db`, SQLite) | Texto |
| Firmas (embeddings) de las fotos de referencia | `project.db` | Una por foto de referencia, más una etiqueta de origen (nombre del archivo) y una huella (hash) de la foto. **No se guarda la foto de referencia.** |
| Caras encontradas en las fotos del evento | `project.db` | Posición de la cara en la foto, puntos de referencia, firma numérica y calidad. |
| Lista de fotos | `project.db` | Ruta relativa a la carpeta elegida, huella, estado. No contiene las fotos. |
| Decisiones y respuestas de revisión | `project.db` | Quién se asignó a qué cara, con historial para deshacer. |
| Miniaturas | Carpeta `cache` del proyecto | Pequeños recortes de caras (160 px) y vistas previas de fotos (320 px) para las pantallas de revisión. Esto **sí son imágenes de caras**. Se pueden regenerar. |
| Copias de seguridad automáticas | Carpeta `backups` | Copias de `project.db` y por tanto con las mismas firmas. |
| Lo exportado | La carpeta que elija el organizador al compartir | Fotos, collages y zips por persona. |

Fuera del proyecto, el programa guarda solo la lista de proyectos recientes (carpeta de configuración del usuario de Windows, `recent-projects.json`: nombre y ruta del proyecto) y preferencias de la interfaz (como el idioma).

**Las fotos originales no se modifican.** El programa las lee, no las copia al proyecto y no escribe en las carpetas de origen. Al exportar, la carpeta de cada persona contiene, en el mismo disco NTFS, un enlace (hardlink) al archivo original, que no ocupa espacio adicional, o bien una copia si no es posible el enlace. Los collages y zips son archivos nuevos. Como las exportaciones son copias o enlaces de los originales, conservan los metadatos de la foto (por ejemplo, fecha y, si la cámara la grabó, la ubicación).

**Duración:** los datos permanecen hasta que se borren. El programa no los elimina por sí solo.

### 4.3 Quién puede ver los datos

Cualquier persona con acceso al computador (o a la carpeta del proyecto, o a un disco o USB donde se copie) con una sesión de Windows abierta. El programa no cifra la carpeta del proyecto. Recomendaciones:

- Usar una cuenta de Windows con contraseña y bloquear la pantalla al alejarse.
- Activar el cifrado de disco (BitLocker, o cifrado de dispositivo de Windows, según la edición).
- No dejar copias del proyecto en USB, correos o nubes personales.
- Borrar los datos al terminar el evento.

### 4.4 Personas desconocidas y la carpeta "Sin identificar"

Los rostros que no coinciden con nadie de la lista y que aparecen en 3 o más fotos distintas se agrupan como "Persona A", "Persona B", etc. Estas son personas que **no se inscribieron** y es probable que no hayan dado autorización: conviene tratarlas con cuidado y no compartir esas carpetas sin revisarlas.

Las caras desconocidas restantes pueden exportarse a una carpeta llamada **"Sin identificar"**. Esta carpeta es **opcional y está desactivada de forma predeterminada**, para que, salvo que el organizador la active a propósito, no se generen carpetas con fotos de personas que nadie identificó. Se activa con la casilla **Incluir carpeta «Sin identificar»** en la pantalla de compartir.

### 4.5 Cómo borrar los datos

| Acción | Qué elimina | Qué conserva |
|---|---|---|
| **Configuración → Privacidad → "Borrar los datos de las caras…"** | Todas las caras encontradas (con sus firmas), las firmas de las fotos de referencia, las decisiones, las miniaturas y todas las copias de seguridad anteriores, y compacta la base de datos. Es irreversible. Existe una prueba automática que revisa los bytes del archivo después del borrado. | Lista de fotos, nombres de las personas y lo exportado. Después de esto, el proyecto ya no puede reconocer a nadie. |
| **Quitar a una persona** (pantalla de la persona) | Su nombre, sus fotos de referencia, las decisiones sobre ella y las copias de seguridad anteriores (se hace una nueva). | Las caras de esa persona que se encontraron en las fotos del evento **siguen en el proyecto** como caras sin asignar; para eliminarlas, use el borrado de datos de las caras. Lo ya exportado tampoco se toca. |
| **Borrar la carpeta del proyecto** (en el Explorador de archivos de Windows) | Todo lo que hay dentro, incluida la base de datos. El programa no tiene un botón para esto. | Las fotos originales y las exportaciones, que están fuera del proyecto. |
| **Borrar las carpetas exportadas** (Explorador de archivos) | Las copias que se entregaron o prepararon. | — |

Para eliminar todo rastro: use "Borrar los datos de las caras", elimine la carpeta del proyecto, elimine las carpetas exportadas que ya no se necesiten (y las copias que se hayan entregado, si corresponde) y vacíe la Papelera de reciclaje. El borrado normal de archivos de Windows no es un borrado forense; el cifrado de disco ayuda en ese caso.

**Desinstalar** el programa (Configuración de Windows → Aplicaciones) quita el programa, no los proyectos ni las fotos, que están en carpetas elegidas por el usuario. Si ya no se necesitan, deben borrarse como se indica arriba.

## 5. Buenas prácticas para organizadores

- **Consentimiento informado por escrito.** El formulario debe cubrir de forma expresa el **reconocimiento facial** (no solo tomar y publicar fotos): para qué se usa, quién lo realiza, cuánto tiempo se conservan los datos, cómo se ejercen los derechos y que la autorización es voluntaria. Para menores de edad, la autorización debe darla su madre, padre o tutor.
- **Que el no autorizar no tenga consecuencias.** Quien no autorice no debe quedar excluido de la actividad; sus fotos simplemente no se inscriben.
- **De 3 a 5 fotos de referencia por persona:** de frente, con un ligero giro a cada lado y una sonriendo; evitar el perfil puro; un solo rostro por foto, nítido, con buena luz. Si la persona suele usar gorra o gafas, incluir una foto así.
- **Compartir cada carpeta solo con esa persona o su familia.** Recuerde que en una foto grupal aparecen otras personas.
- **Revisar** las carpetas "Persona X" y "Sin identificar" antes de compartir cualquier cosa.
- **Proteger el computador** (contraseña, cifrado de disco) y no copiar el proyecto a dispositivos sin protección.
- **Borrar los datos al terminar el evento** y no conservarlos "por si acaso".
- **No usar fotos de personas reales como datos de prueba** sin su autorización.
- **Tener a mano un canal de contacto** para que las personas puedan pedir acceso, corrección o borrado (ver [sección 9](#9-contacto-y-solicitudes-sobre-datos-personales)).

## 6. Limitaciones

El reconocimiento facial es una estimación, no una certeza.

- **Pueden ocurrir errores:** confundir a dos personas parecidas (por ejemplo, hermanos) o no encontrar a una persona que sí aparece.
- Los casos más difíciles son: caras tapadas (mascarilla, gorra, manos), perfiles, caras pequeñas o borrosas en fotos grupales, poca luz, y cambios de aspecto respecto a las fotos de referencia.
- Los umbrales iniciales no se han calibrado con un conjunto grande de fotos reales. En una prueba interna pequeña (28 fotos, 4 personas) no hubo asignaciones a una persona equivocada, pero sí hubo personas no encontradas. Es una prueba pequeña, no una garantía.
- Por eso existe la **revisión humana**: los casos dudosos nunca se asignan solos, y se pueden quitar fotos de la carpeta de una persona. Aun así, una persona puede equivocarse al revisar, por lo que antes de compartir conviene dar un vistazo a las carpetas.
- Las fotos HEIC, RAW y videos no están soportados (se indican como no compatibles).

## 7. Avisos legales

> Esta sección es informativa y **no constituye asesoría jurídica**. Consulte a un abogado con experiencia en protección de datos antes de usar el programa con datos reales.

### 7.1 Software sin garantía

Lumen Faces se distribuye bajo la **licencia MIT** (archivo [`LICENSE`](../LICENSE)) "tal cual" (*as is*), sin garantía de ningún tipo, expresa o implícita, incluida la de comerciabilidad, idoneidad para un fin determinado o ausencia de errores. Los autores no son responsables de reclamaciones o daños derivados de su uso.

### 7.2 Responsable del tratamiento

Quien usa el programa (la organización, grupo o persona que carga fotos y datos de otras personas) es el **Responsable del Tratamiento** de esos datos, y no los autores del programa. Los autores no reciben, no ven ni tienen acceso a los datos que se procesan, porque todo ocurre en el computador de quien lo usa. A la organización le corresponde obtener las autorizaciones, atender las solicitudes de las personas, proteger los datos y borrarlos cuando ya no se necesiten.

### 7.3 Colombia

Referencias (se citan solo los artículos que se verificaron en los textos publicados en los normogramas oficiales):

- **Ley Estatutaria 1581 de 2012** (protección de datos personales):
  - Art. 5: los datos biométricos se consideran **datos sensibles**.
  - Art. 6: el tratamiento de datos sensibles está prohibido, salvo excepciones, entre ellas la **autorización explícita** del titular.
  - Art. 7: el tratamiento de datos de **niños, niñas y adolescentes** está proscrito, salvo datos de naturaleza pública, con las condiciones que la regulación y la jurisprudencia establecen (respeto de sus derechos prevalentes).
  - Art. 8: derechos de los titulares (conocer, actualizar y rectificar sus datos, entre otros, y presentar quejas ante la SIC).
  - Art. 9: autorización previa e informada del titular, obtenida de manera que pueda consultarse después.
  - Art. 17: deberes de los responsables (por ejemplo, conservar la autorización y adoptar un manual interno de políticas).
  - Art. 19: la **Superintendencia de Industria y Comercio (SIC)**, a través de su Delegatura para la Protección de Datos Personales, es la autoridad de protección de datos.
- **Decreto 1377 de 2013**, compilado en el **Decreto Único Reglamentario 1074 de 2015** (Sector Comercio, Industria y Turismo):
  - Art. 12 del Decreto 1377 (compilado en el art. 2.2.2.25.2.9 del Decreto 1074): requisitos especiales para el tratamiento de datos de niños, niñas y adolescentes: debe responder y respetar su interés superior y asegurar el respeto de sus derechos fundamentales.
  - Art. 6 del Decreto 1377 (compilado en el art. 2.2.2.25.2.3): en datos sensibles se debe informar al titular que no está obligado a autorizar su tratamiento, y se requiere su consentimiento explícito.

Dependiendo del caso, también pueden aplicar otras obligaciones (como el Registro Nacional de Bases de Datos, la política de tratamiento y el aviso de privacidad). Un abogado puede indicar cuáles corresponden a su organización. La norma vigente puede cambiar: verifique siempre el texto actualizado en la página de la SIC ([sic.gov.co](https://www.sic.gov.co)).

### 7.4 Otras jurisdicciones

Si participan personas ubicadas en otros países, pueden aplicar otras leyes. Por ejemplo, en la Unión Europea el Reglamento General de Protección de Datos (RGPD/GDPR) considera los datos biométricos usados para identificar a una persona como una categoría especial de datos (art. 9) con reglas más estrictas.

### 7.5 Usos prohibidos

No use Lumen Faces para vigilancia, para seguir o identificar a personas sin su consentimiento, para elaborar perfiles, ni para ningún fin ilícito o que vulnere derechos de terceros.

### 7.6 Licencias de terceros

Los modelos y bibliotecas incluidos tienen sus propias licencias, listadas en [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md): YuNet (MIT), AuraFace-v1 (Apache-2.0) y ONNX Runtime (MIT), entre otras. El único componente que no es de código abierto es `DirectML.dll` de Microsoft, que se redistribuye bajo los *Microsoft Software License Terms*; su texto está en [`third_party/DirectML-LICENSE.txt`](../third_party/DirectML-LICENSE.txt) y permite redistribuirlo dentro de aplicaciones para Windows. Ningún modelo de InsightFace se usa ni se incluye.

### 7.7 Aviso

Este documento no es asesoría jurídica. Consulte a un abogado.

## 8. Preguntas frecuentes

**¿Suben mi cara a internet?**
No. El programa no tiene ninguna función que envíe fotos o datos por internet, y su ventana tiene bloqueadas las conexiones externas. Funciona sin conexión. La única conexión que puede hacer es una búsqueda opcional de nuevas versiones (solo si usted lo acepta, y se puede desactivar en Configuración): lee de GitHub el número de la última versión y sus notas, y no envía nada sobre usted ni sus fotos. Ver [4.1](#41-sin-conexión-sin-cuentas-sin-telemetría) para los límites de lo verificable sobre componentes de Microsoft.

**¿Entrenan una IA con mis fotos?**
No. Los modelos ya vienen entrenados y el programa solo los ejecuta. No tiene código de entrenamiento y, además, los datos no salen del computador.

**¿Pueden reconocerme en otras fotos fuera del campamento?**
El programa solo compara caras dentro del proyecto de ese evento, con las carpetas que el organizador carga. No tiene una base de datos global ni búsqueda en internet. Quien tenga acceso al proyecto, o a sus propias copias de las fotos, podría compararlas con otro programa; por eso la organización debe proteger el proyecto y borrar los datos.

**¿Mi cara se guarda como una foto?**
Se guarda una firma numérica (512 números) por cada foto de referencia y por cada cara encontrada. Para las pantallas de revisión se guardan también pequeños recortes de caras (160 px) en la carpeta del proyecto. Los recortes y las firmas se eliminan con "Borrar los datos de las caras".

**¿Se modifican las fotos originales?**
No. El programa solo las lee. Las exportaciones son enlaces o copias; los collages y zips son archivos nuevos.

**¿Cómo pido que borren mis datos?**
Escriba a la organización del evento (ver [sección 9](#9-contacto-y-solicitudes-sobre-datos-personales)). La organización puede quitar a la persona del proyecto, borrar los datos de las caras y eliminar sus carpetas exportadas. Si no recibe respuesta, en Colombia puede presentar una queja ante la SIC.

**¿Quién ve mis datos?**
Quien tenga acceso al computador o a la carpeta del proyecto. Los autores del programa no los reciben.

**¿Se equivoca el programa?**
Puede equivocarse. Por eso los casos dudosos pasan por revisión humana y se pueden quitar fotos de la carpeta de una persona.

**¿Qué pasa con mis datos cuando termina el evento?**
Permanecen hasta que la organización los borre. La buena práctica es borrarlos al terminar el evento.

**¿Mis hijos menores pueden participar?**
Solo con la autorización de su madre, padre o tutor, que debe cubrir expresamente el reconocimiento facial. Quien no autorice no debe quedar excluido de la actividad.

**¿Si desinstalan el programa se borran los proyectos?**
No. Los proyectos y fotos están en carpetas elegidas por el usuario, fuera de la carpeta de instalación, y no se tocan al desinstalar. Se deben borrar aparte.

**¿Qué hago si no quiero que mi hijo aparezca en una carpeta que se compartió?**
Pídale a la organización que lo quite del proyecto y que retire las copias entregadas; la organización también puede borrar las exportaciones que haya hecho.

## 9. Contacto y solicitudes sobre datos personales

> Esta sección la completa la organización que usa el programa. Los autores de Lumen Faces no reciben solicitudes sobre datos de otras organizaciones.

- Responsable del Tratamiento: **[nombre de la organización]**
- Correo para consultas y solicitudes (acceso, corrección, supresión, revocación de la autorización): **[correo]**
- Teléfono o dirección (opcional): **[dato]**
- Plazo de respuesta: **[plazo definido por la organización, de acuerdo con la ley]**
- Política de tratamiento de datos: **[enlace o ubicación]**

Plantilla de línea: `[nombre de la organización] — [correo]`

Si la respuesta no es satisfactoria, en Colombia es posible presentar una queja ante la Superintendencia de Industria y Comercio (SIC).
