<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="128"></p>

<h1 align="center">ViceLauncher</h1>

<p align="center">
  <strong>Un launcher rápido y estable para ports de GTA en PC, hecho en Rust.</strong><br>
  Encuentra el port que va con tu PC, instálalo con un clic y juega. Para Windows, macOS, Linux y la Steam Deck. Y entra en servidores multijugador desde la misma ventana.
</p>

<p align="center">
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Última versión" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?style=for-the-badge&label=download&color=7B5CFF"></a>
  <a href="#hecho-en-rust"><img alt="Hecho en Rust" src="https://img.shields.io/badge/made%20in-Rust-CE422B?style=for-the-badge&logo=rust&logoColor=white"></a>
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Launchers abiertos" src="https://img.shields.io/endpoint?style=for-the-badge&url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers"><img alt="Estrellas" src="https://img.shields.io/github/stars/LuckyHead11/ViceLauncher?style=for-the-badge&color=E0A93B"></a>
</p>

<p align="center">
  <a href="#instalación">Instalación</a> &middot;
  <a href="#jugar-en-línea">En línea</a> &middot;
  <a href="#hecho-en-rust">Rust</a> &middot;
  <a href="#funciones">Funciones</a> &middot;
  <a href="#ports-incluidos">Ports</a> &middot;
  <a href="#el-vice-board">Vice Board</a> &middot;
  <a href="#seguridad-y-privacidad">Privacidad</a> &middot;
  <a href="#solución-de-problemas">Ayuda</a>
</p>

<p align="center"><a href="README.md">English</a> &middot; <a href="README.de.md">Deutsch</a> &middot; <strong>Español</strong> &middot; <a href="README.fr.md">Français</a> &middot; <a href="README.pt.md">Português</a> &middot; <a href="README.ru.md">Русский</a> &middot; <a href="README.zh-CN.md">简体中文</a></p>

<p align="center"><img src="screenshots/play.png" alt="La pestaña Jugar, con un port recomendado, tus ports instalados y el Vice Board" width="900"></p>

> [!IMPORTANT]
> ViceLauncher no incluye archivos del juego. Cada port usa la copia que ya tienes, enlazada a la carpeta del port en vez de copiada.

> [!NOTE]
> El launcher se puede poner en español en la primera página de la configuración o en Ajustes, Apariencia, desde la versión 3.0.7. Si algo no coincide, vale la [versión en inglés](README.md).

## Jugar en línea

**El multijugador va incluido.** La pestaña **En línea** reúne en una lista todos los servidores de FasterMP, VI:MP, AmericasM y LeonidaMP, con jugadores en directo de [PortWatch](https://portwatch-vi.xyz/servers/). Elige uno y pulsa **Unirse**.

- **Se instala solo.** El launcher descarga el mod multijugador de la web de su autor, lo pone en tu port, fija tu nombre de jugador y te lleva al servidor (Windows).
- **Tú eliges el port** de cada mod. Solo se ofrecen los ports en los que funciona.
- **Encuentra tu servidor.** Busca, filtra por mod, tipo e idioma, y deja tus favoritos arriba.
- **Tu partida en solitario sigue igual.** FasterMP, VI:MP y LeonidaMP se retiran del port después de jugar en línea.

Los mods multijugador son de otras personas. En Linux y macOS puedes ver la lista y copiar el nombre o la dirección de un servidor.

## Hecho en Rust

ViceLauncher 3 se escribió de nuevo desde cero en [Rust](https://www.rust-lang.org), para que sea rápido y estable.

- **Rápido.** Es un programa nativo que dibuja tu tarjeta gráfica. No lleva un navegador dentro ni hay que instalar nada más antes de usarlo.
- **Estable.** Rust descarta muchos tipos de errores de memoria antes de crear el programa. Las descargas, instalaciones y comprobaciones van en segundo plano, así que la ventana siempre responde.
- **Igual en todas partes.** Windows, macOS, Linux y la Steam Deck comparten un solo programa y un solo código, con las mismas pantallas. Las pruebas se ejecutan en los tres sistemas.

## De un vistazo

| | |
| --- | --- |
| **Multijugador incluido** | Servidores de FasterMP, VI:MP, AmericasM y LeonidaMP en una lista. Unirse instala el mod y te lleva allí (Windows). |
| **Hecho en Rust** | Un programa nativo y rápido para Windows, macOS, Linux y la Steam Deck. |
| **Ports valorados para tu PC** | Mira cómo encaja cada uno con tu gráfica, procesador y memoria. |
| **Preajustes gráficos** | Un control de Ultra FPS a Ultra calidad, en todo port con opciones de imagen. |
| **Páginas a tu manera** | Ordena Jugar y la página de cada port con paneles reales que arrastras y cambias de tamaño. |
| **Los mejores ajustes, sin buscarlos** | Vuelos de prueba cortos por la ciudad eligen el preajuste gráfico para tu PC. |
| **Mandos** | PlayStation 4 y 5, Xbox, Switch, Steam, 8BitDo y casi todos los demás, con reasignación, inclinación y control del ratón. |
| **Mods** | Todos los mods de PortWatch, sin los otros launchers, con lo que encontraron sus probadores en tu port. |
| **Partidas** | Copias antes de cada inicio, una partida para todos los ports y progreso de la historia. |
| **Informes de sesión** | Fotogramas, mínimos, memoria y un gráfico de cada vez que juegas. |
| **Análisis de virus** | Los ports y mods se analizan antes de instalarse: con Microsoft Defender en Windows, o con ClamAV en Linux si lo tienes. |

## Funciones

### Ports

<img src="screenshots/port.png" alt="La pestaña Ports con la página de un port abierta" width="100%">

- **Una lista que cambia con los proyectos.** Muestra los diez primeros de [PortWatch](https://portwatch-vi.xyz) y algunos [más](#ports-incluidos). Los que instalaste siempre siguen en ella, y una tarjeta en la esquina avisa cuando aparece uno nuevo.
- **Valorados para tu PC.** Un borde dorado marca el port más avanzado de los que funcionan en él.
- **Cómo les va a otros.** La página de un port muestra los fotogramas habituales de quienes tienen tu gráfica, cuando hay datos suficientes, y todas sus reseñas.
- **Un clic para instalar.** El juego se enlaza a la carpeta del port, así que solo ocupa el espacio de sus propios archivos. larp-more-better es la excepción: prepara su propia copia, de unos 65 GB.
- **Instala varios seguidos,** y pausa u omite cualquiera.
- **Elige una versión.** Sigue la última o fija una anterior.
- **Copias de ports retirados.** Cuando un port ya no está en GitHub, el launcher busca una copia en GTA HUB. Esas copias no traen suma de comprobación. Puedes desactivarlo en **Ajustes, Actualizaciones**.
- **Errores explicados con claridad.** Una instalación fallida o un cierre inesperado tiene su propia página, con cosas que probar.
- **Tus propios ports.** Añade un port que no esté en la lista.
- **Una revisión de tu PC.** Muestra qué impediría o frenaría un port y cómo arreglarlo.
- **Páginas a tu manera.** Con el engranaje de Jugar y de la página de un port instalado arrastras los paneles reales, cambias su tamaño y ves una vista previa. Puedes guardar los diseños, y cada port puede tener el suyo.
- **Vuelve atrás tras una mala actualización.** Se conserva la versión anterior. Un clic la recupera, y tus partidas se quedan.
- **Ports que se retiraron.** Siguen en tu lista una semana, o para siempre si quieres. Un ajuste los muestra todos.

### Opciones

<img src="screenshots/options.png" alt="Las opciones de un port, con el control de preajustes gráficos" width="100%">

- **Cinco preajustes:** Ultra FPS, FPS, Equilibrado, Calidad y Ultra calidad.
- **Sugerencias para tu gráfica,** que aplicas con un clic.
- **Cada opción explicada con claridad,** según la documentación del propio port, en grupos en los que puedes buscar.
- **Buscar mis mejores ajustes.** Elige los fotogramas por segundo que quieres, y hasta tres vuelos de prueba cortos encuentran el mejor preajuste que los mantiene. En Windows, con [VIrage](https://github.com/VIrage-bench/VIrage).
- **Códigos de configuración.** Envía a un amigo tus opciones y mods de un port como un código corto. Verá cada cambio antes de usarlo.

### Mandos

<table>
  <tr>
    <td width="50%"><img src="screenshots/input.png" alt="Vista en directo de un mando"></td>
    <td width="50%"><img src="screenshots/tilt.png" alt="Control por inclinación con un mando en 3D"></td>
  </tr>
  <tr>
    <td align="center"><sub>La vista en directo muestra lo que pulsas y lo que recibe el juego.</sub></td>
    <td align="center"><sub>El control por inclinación gira con el mando en tus manos.</sub></td>
  </tr>
</table>

- **PlayStation 4 y 5, Xbox, Switch 1 y 2, los dos Steam Controller, 8BitDo y casi todos los demás.** Dos Joy-Con funcionan como un solo mando.
- **Tu distribución.** Cambia cualquier botón, ajusta sticks y gatillos y guárdalo todo en perfiles.
- **Ratón e inclinación.** Mueve el ratón con un stick o inclinando el mando, y conduce o mira inclinándolo. Los mandos de Xbox no tienen sensor de movimiento, así que con ellos no funciona.
- **Volver al launcher.** Mantén HOME, Xbox o PS 5 segundos para pasar del juego al launcher, y otra vez para volver.
- **El propio launcher** se puede usar con un mando: A selecciona, B vuelve, y LB y RB cambian de pestaña.

#### Teclado y ratón

No tienes que añadir nada: los ports tienen su propio modo de teclado y ratón, en el que las teclas actúan como un mando. Dos complementos te dan controles de PC de verdad. **Usa uno de ellos, no los dos.**

| | TrueKeys | JF PC Native Controls |
| --- | --- | --- |
| **Dónde está** | **Mandos, Configuración** | **Mods** |
| **Se instala para** | Tu juego, así que lo comparten todos los ports de abajo | Un port cada vez |
| **Funciona con** | VODKA, Vodka Continued, Tequila, victory-bogdy, Suspect y PengVIn | VODKA, Larpcity, larp-more-better, victory-bogdy y Darner |
| **Cambiar teclas** | En su propio programa | F2 en el juego |

- **¿No lo tienes claro?** Empieza con el modo del propio port. Si quieres controles de PC de verdad, usa TrueKeys si tu port está en su columna, y JF PC Native Controls para larp-more-better, Larpcity y Darner.
- **¿Añadiste los dos?** Mientras JF PC Native Controls está activado, ViceLauncher deja TrueKeys fuera de ese port.
- **El motor Native de Tequila** no funciona con TrueKeys. Su motor normal, sí.

### Mods

<img src="screenshots/mods.png" alt="La pestaña Mods" width="100%">

- **Todos los mods de PortWatch,** sin los otros launchers que incluye, con lo que encontraron sus probadores en cada port. El launcher avisa antes de añadir un mod sin confirmar para el tuyo. Unos pocos no se pueden instalar por ti, y dicen por qué.
- **Mods instalados.** Míralos por port, actívalos o desactívalos, actualízalos o quítalos, y añade con un clic un mod que ya usas en otro port.
- **Conjuntos.** Guarda conjuntos de mods con nombre para un port y cambia entre ellos.
- **Sin mods.** Inicia un port una vez sin sus mods. Si un mod causó un cierre, el informe lo nombra.
- **Tus propios archivos.** Añade un mod desde un archivo y quítalo limpiamente después.
- **¿Funcionan estos mods?** Después de jugar con un mod, di si funcionó. Cada mod muestra lo que otros jugadores dijeron en cada port.
- **Nativa o Clásica.** Indica para qué versión de Tequila, Suspect o Vodka Continued es un mod. Espera mientras juegas a la otra.

### Partidas

- **Un gestor de partidas para cada port.** Guarda partidas con un nombre, y luego restáuralas, expórtalas o bórralas.
- **Copias automáticas** antes de cada inicio y de cada actualización.
- **Sincronizar partidas.** Usa una partida en todos tus ports. Antes se copia la propia de cada uno.
- **Progreso de la historia,** leído de la propia partida.

### Estadísticas

<table>
  <tr>
    <td width="50%"><img src="screenshots/session.png" alt="El informe de una sesión"></td>
    <td width="50%"><img src="screenshots/stats.png" alt="La página Estadísticas"></td>
  </tr>
  <tr>
    <td align="center"><sub>Una sesión, con sus fotogramas de principio a fin.</sub></td>
    <td align="center"><sub>Todas las sesiones juntas, de cada port.</sub></td>
  </tr>
</table>

- **Un informe por sesión:** media, mediana, 1% y 5% más bajos, un gráfico de fotogramas, CPU, memoria y memoria de vídeo, y capturas. Se guardan los 20 últimos por port.
- **El principio no cuenta,** 10 minutos si no lo cambias, para que la carga y los shaders no perjudiquen a un port.
- **Una consola en directo** muestra la salida del port, los fotogramas y la memoria mientras funciona.
- **Compartir es cosa tuya.** Un informe solo sale de tu PC si pulsas **Compartir**, con hasta cinco capturas que marques.
- **Fotogramas por segundo en todos los ports,** también en los que no los muestran, con los reales y los generados como dos líneas en un gráfico. En Windows y Linux.

### A tu gusto

<table>
  <tr>
    <td width="50%"><img src="screenshots/themes.png" alt="Cinco temas en una imagen: Light, Nord, Gruvbox Dark, Dracula y Tokyo Night"></td>
    <td width="50%"><img src="screenshots/setup.png" alt="La primera página de la configuración"></td>
  </tr>
  <tr>
    <td align="center"><sub>Light, Nord, Gruvbox Dark, Dracula y Tokyo Night, cinco de las 14 opciones.</sub></td>
    <td align="center"><sub>Una breve configuración para empezar.</sub></td>
  </tr>
</table>

- **14 temas,** movimiento reducido, alto contraste, texto en negrita y colores de estado aptos para daltónicos.
- **Steam.** Añade a Steam el launcher o cualquier port instalado.
- **Cachés.** Mira cuánto ocupan los shaders y descargas de cada port, y bórralos.
- **Herramientas de IA.** Claude Code y OpenCode pueden controlar el launcher con un servidor MCP local. Está desactivado hasta que lo actives en **Ajustes, Avanzado**, y solo responde en este PC.

## Ports incluidos

ViceLauncher sabe instalar, iniciar y configurar estos. La lista del launcher muestra los diez primeros de PortWatch, además de Coroq, VODKA, Vodka Continued y todos los que instalaste, así que cambia. El [Vice Board](https://luckyhead11.github.io/ViceLauncher/) tiene las puntuaciones y reseñas actuales.

| Port | Gráficas | Linux | Qué es |
| --- | --- | --- | --- |
| AMER | NVIDIA, AMD | Proton | Derivado de LarpCity para gráficas de 6 u 8 GB, con versiones aparte para las que no tienen trazado de rayos. |
| CNF 2.0 | NVIDIA, AMD | Proton | Una nueva reescritura D3D12 del port Larpcity, con FSR 4, DLSS, generaci?n de fotogramas y una interfaz solo para mando. |
| Coroq | NVIDIA, AMD, Intel | Proton | Un port nacido de Kelvaroq. ViceLauncher inicia su motor directamente. |
| Darner | NVIDIA | Proton | La versión NVIDIA de VIctory como programa propio, con ajustes en F1 y datos en F3. |
| Larpcity AMD | AMD | No | Larpcity con los arreglos para AMD, generación de fotogramas FSR y Anti-Lag 2. |
| larp-more-better | NVIDIA, AMD | Proton | DLSS, FSR y XeSS, generación de fotogramas, perfiles de hardware y un menú en F10. |
| PengVIn | AMD | Nativo | Un port solo para Linux y gráficas Radeon RDNA 2, 3 y 4, compilado desde el código. |
| WingVIn | AMD | No | La versión para Windows de PengVIn, para gráficas Radeon RX 6000, 7000 y 9000 con Resizable BAR. |
| SHADDER | NVIDIA, AMD, Intel | Proton | Para gráficas de 6 GB o más, con DLSS, XeSS, FSR y generación de fotogramas. |
| Suspect | NVIDIA | Proton | Un port de la línea de VIctory con todos los reescaladores en la descarga, fotogramas en pantalla con F9 y ajustes en F10. |
| Tequila | NVIDIA | Proton | Un port de la línea de VODKA con su propio launcher y una preparación equilibrada de los shaders. |
| Vice-Tay | NVIDIA | Proton | Un derivado de VIctory ajustado en una RTX 4090. |
| VIctory lowmem | NVIDIA | Proton | Hecho para una gráfica de 6 GB y 16 GB de memoria. |
| VIctory xmem | AMD | Nativo | Un port solo para Linux que conecta la memoria del juego directamente con la gráfica. |
| VODKA | NVIDIA, AMD | Proton | Un derivado de Larpcity. **Ya no se mantiene**; la 0.9.2 es la última versión. |
| Vodka Continued | NVIDIA, AMD | Proton | Continúa VODKA, sobre todo con arreglos de memoria y tirones. |

## Instalación

Descarga la versión más nueva desde [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest). El launcher no necesita nada más. Las herramientas que pide un port se instalan con él.

### Windows

Necesita Windows 10 22H2 de 64 bits o Windows 11.

1. Ejecuta **ViceLauncher-Setup-\<version\>.exe**. Se instala solo para ti, así que no pide un administrador.
2. Si aparece SmartScreen, elige **Más información** y luego **Ejecutar de todas formas**. El instalador no está firmado.

¿Sin instalador? Descomprime **ViceLauncher-\<version\>-portable-win-x64.zip** donde quieras y ejecuta `ViceLauncher.exe`. Deja a su lado los archivos y carpetas. Los ajustes siguen yendo a tu carpeta de usuario; pon un archivo vacío llamado `portable.txt` junto al programa para guardarlos también ahí.

### macOS

Necesitas un Mac con chip de Apple (M1 o posterior) y macOS 15 o posterior.

1. Descomprime **ViceLauncher-\<version\>-macos-arm64.zip**, mueve **ViceLauncher** a la carpeta **Aplicaciones** y ábrelo.
2. macOS dice que no puede comprobar la app, porque no está firmada con una cuenta de desarrollador de Apple. Cierra el mensaje, abre **Ajustes del Sistema, Privacidad y seguridad** y pulsa **Abrir igualmente**.

Estos ports funcionan en un Mac:

| Port | Necesita |
| --- | --- |
| WinMac | Cualquier chip de Apple, Rosetta y Game Porting Toolkit de Apple |
| BareMetalVI | Cualquier chip de Apple, sin instalar nada más |
| larp-macos | M3 o posterior, macOS 27, 24 GB de memoria y CrossOver Preview |

La medición de fotogramas y **Buscar mis mejores ajustes** aún no funcionan en un Mac.

### Linux

Necesita un sistema de 64 bits como Ubuntu 24.04, Debian 13, Fedora 40 o posterior, y un controlador gráfico con Vulkan. Los ports de Windows también necesitan Steam con una versión de Proton.

**AppImage**, que puede actualizarse solo:

```sh
chmod +x ViceLauncher-<version>-linux-x86_64.AppImage
./ViceLauncher-<version>-linux-x86_64.AppImage
```

<details>
<summary><strong>Debian, Ubuntu, Mint, Fedora o sin root</strong></summary>

**Debian, Ubuntu, Mint:**

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb
```

**Fedora:**

```sh
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm
```

**Tarball o zip**, solo para tu usuario y sin root:

```sh
tar -xzf ViceLauncher-<version>-linux-x86_64.tar.gz
cd ViceLauncher-<version>-linux-x86_64
./install-linux.sh
```

</details>

Puede que los mandos necesiten permiso una vez. La página **Configuración** de la pestaña **Mandos** lo hace por ti y te pide la contraseña.

### Steam Deck

Usa el AppImage en el modo Escritorio y pulsa **Añadir ViceLauncher a Steam** en **Ajustes, General**. Desde el modo Juego se abre a pantalla completa, con texto y botones más grandes. También puedes añadir a Steam cada port instalado. Deja desactivada en esas entradas la opción de Steam que fuerza una herramienta de compatibilidad de Steam Play, porque el launcher ya usa Proton por su cuenta.

### Primer inicio

Una breve configuración pide dos carpetas y algunas elecciones:

1. **La carpeta del juego**, la que contiene `game_scarlett_master.exe`.
2. **Una carpeta para los ports** en la misma unidad. El juego no se puede enlazar a otra unidad.

Después elige un port y pulsa **Instalar** y **Jugar**. El primer inicio de un port puede tardar, porque compila sus shaders.

## Actualizar

- **Los ports** muestran un botón para actualizar, con las notas de la versión. **Ajustes, Actualizaciones** puede buscar cada cierto tiempo y actualizarlos por ti.
- **El launcher instalado en Windows, el zip portátil, la app de Mac, el AppImage y el tarball** se actualizan solos y abren la versión nueva al terminar. Una actualización grande muestra los cambios en una página completa; una de arreglos, en una ventana pequeña.
- **Los paquetes `.deb` y `.rpm`**, no. Descarga el paquete nuevo e instálalo de la misma forma.

¿Vienes de la 2.6 o anterior? Los ajustes, ports y partidas se leen de las mismas carpetas que antes.

## El Vice Board

[El sitio público](https://luckyhead11.github.io/ViceLauncher/) funciona sin instalar nada. Muestra quién juega, lo avanzado que está cada port, reseñas, hardware y los informes de sesión que la gente decidió compartir. Cada port tiene su página.

Compartir datos y reseñas es opcional. [Qué se envía, exactamente](https://luckyhead11.github.io/ViceLauncher/privacy.html) enumera cada dato. Puedes cambiar tu respuesta en **Ajustes, General**.

## Seguridad y privacidad

- **Un aviso cuenta el launcher.** En el primer inicio envía al Vice Board un número aleatorio, su versión y si usa Windows, macOS o Linux, antes de que elijas nada sobre compartir.
- **Todo lo demás lo decides tú.** Si compartes, también envía tu hardware, el port que usas, cómo fue y qué mods de la lista estaban activados. Nunca se envían tu nombre, cuenta, carpeta del juego, partidas ni registros.
- **El launcher solo lee la carpeta del juego.** Los ports reciben enlaces a ella. Si un port cambia un archivo del juego mediante un enlace, el launcher no puede impedirlo, pero lo comprueba al cerrarse el port y te avisa.
- **Otras conexiones** son PortWatch, GitHub y los demás sitios que alojan ports, y las herramientas que un port necesita para compilarse.
- **Los informes de cierres** se abren en el navegador, para que puedas leerlos y cambiarlos antes de enviarlos.
- **Cada port y mod se analiza en busca de virus** antes de descomprimirlo, con Microsoft Defender en Windows y ClamAV en Linux si lo tienes. Un port que se compila desde el código se analiza antes. La página del port muestra el resultado, y puedes desactivarlo en **Ajustes, Actualizaciones**.
- **La pestaña En línea** lee la lista de servidores de PortWatch. Al unirte se descarga el mod multijugador de la web de su autor y se comprueba con su suma de verificación; AmericasM no publica ninguna.

## Solución de problemas

- **El teclado no hace nada en un port.** Si añadiste los dos complementos de teclado, quita uno; mira [Teclado y ratón](#teclado-y-ratón).
- **No pasa nada al pulsar Jugar.** Revisa la carpeta del juego en **Ajustes, General** y luego abre el último registro desde las **Herramientas** del port.
- **El gestor de partidas muestra otra carpeta.** Usa ahí **Cambiar carpeta**.
- **Una sesión no tiene fotogramas.** El port no los informa y el launcher no pudo medirlos. El informe guarda todo lo demás.
- **Una sesión no tiene capturas en Linux.** Instala `grim`, `spectacle`, `scrot` o ImageMagick.
- **El launcher no encuentra Proton.** Instala Steam y una versión de Proton, y reinicia el launcher.
- **¿Otra cosa?** [Abre una incidencia](https://github.com/LuckyHead11/ViceLauncher/issues) y adjunta el registro.

## Para usuarios avanzados

<details>
<summary><strong>Dónde se guarda todo</strong></summary>

| Qué | Windows | Linux |
| --- | --- | --- |
| Ajustes y registros | `%LOCALAPPDATA%\ViceLauncher` | `~/.local/share/ViceLauncher` |
| Partidas con nombre y copias | `saves` en esa carpeta | igual |
| Informes de sesión | `sessions` en esa carpeta | igual |
| Ports | la carpeta que elegiste | igual |

En un Mac, los ajustes y registros están en `~/Library/Application Support/ViceLauncher`, y lo demás es igual.

Al desinstalar el launcher, estas carpetas se quedan. Bórralas tú para eliminarlo todo.

</details>

<details>
<summary><strong>Línea de comandos</strong></summary>

El programa instalado también funciona sin ventana:

```sh
vicelauncher --list            # ports y lo que está instalado
vicelauncher --install <id>    # instala un port
vicelauncher --update <id>     # actualiza un port instalado
vicelauncher --run <id>        # inicia un port y espera a que se cierre
vicelauncher --shortcut <id>   # pone un acceso directo en el escritorio
vicelauncher --help            # todo lo demás
```

</details>

<details>
<summary><strong>Compilar desde el código</strong></summary>

Todo el launcher está en `rust/`. Necesitas Rust 1.100.1; `rust/rust-toolchain.toml` lo elige por ti.

```sh
cd rust
cargo run -p vicelauncher                 # compilar e iniciar
cargo test --workspace                    # pruebas
cargo run -p vicelauncher -- --selftest   # autocomprobación
```

En Ubuntu, instala antes esto:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libdbus-1-dev
```

Para crear los paquetes de Linux, ejecuta `cargo build --release --locked -p vicelauncher` en `rust` y luego `./scripts/build-linux.sh --fetch-appimagetool` en la carpeta principal. Quedan en `dist/`.

Los antiguos launchers en C# y Python siguen en `src/` y `linux/`, pero ya no reciben actualizaciones.

</details>

## Traducciones

Esta página, el launcher y el Vice Board se pueden traducir. [Cómo ayudar](Languages/README.md).

## Historial de estrellas

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=light&legend=top-left" />
   <img alt="Gráfico del historial de estrellas" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

<p align="center">Si ViceLauncher te ha servido, <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers">una estrella</a> ayuda a que otros lo encuentren.</p>

portwatch-verify-emtqhh5xow8j
