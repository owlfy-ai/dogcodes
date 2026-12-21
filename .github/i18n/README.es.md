<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# Un objetivo. Varios agentes.

Describe lo que quieres crear. dog.codes coordina a los agentes de tus equipos para planificar, programar, probar y revisar el código.

[Sitio web](https://dog.codes) · [Descargar](https://github.com/owlfy-ai/dogcodes/releases/latest) · [Ver demo](https://dog.codes/#workflow) · [Funciones](#features) · [Primeros pasos](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <a href="../../.github/i18n/README.ja.md">日本語</a> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <strong>Español</strong> · <a href="../../.github/i18n/README.fr.md">Français</a> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## Di qué necesitas y tus agentes trabajan en equipo

Los agentes investigan y desarrollan en paralelo, revisan el código de sus compañeros y prueban juntos el navegador, el ordenador y el móvil.

> Que los alumnos retomen una clase en el ordenador o el móvil justo donde la dejaron en la web. Al recuperar la conexión, el móvil no debe borrar el progreso reciente. Haz las pruebas y espera mi aprobación antes de subir el código y publicar la web.

[![Investigación → Decisión → Desarrollo → Revisión → Pruebas → Corrección → Publicación](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Antigravity crea los controles web, Claude Code adapta el reproductor de escritorio y OpenCode gestiona la sincronización sin conexión. Tras la revisión cruzada, la prueba conjunta detecta que el vídeo retrocede de 12:30 a 08:00 al reconectar el móvil. OpenCode lo corrige y las tres pruebas pasan. Autorizas el envío y fusionas el código para activar el despliegue de la web.

| Programa con varios agentes | dog.codes |
| --- | --- |
| **Cambia de agente sin perder el hilo** | Consulta las cuotas y sus reinicios. Pasa la conversación y el historial al siguiente agente. |
| **Prueba dos versiones a la vez** | Bifurca la conversación y compara cambios en árboles de trabajo Git aislados. |
| **Prueba la aplicación** | Los agentes compatibles prueban en el navegador, el escritorio o un simulador móvil, corrigen y repiten las pruebas. |
| **Reparte el trabajo entre equipos** | Elige un equipo vinculado con @ o abre un proyecto por SSH. Sigue la compilación en el chat. |

## Agentes compatibles

Conecta los agentes que ya utilizas. Las 15 integraciones siguientes están implementadas; los modelos, las aprobaciones, las métricas y la recuperación dependen del agente y de su versión. Instala cada agente e inicia sesión con sus herramientas oficiales.

<p align="center">
  <a href="https://developers.openai.com/codex/"><img src="../../.github/images/readme/agents/codex.png" alt="Codex" height="36" /></a>
  <a href="https://code.claude.com/docs/en/overview"><img src="../../.github/images/readme/agents/claude-code.png" alt="Claude Code" height="36" /></a>
  <a href="https://www.kimi.com/"><img src="../../.github/images/readme/agents/kimi.png" alt="Kimi Code" height="36" /></a>
  <a href="https://grok.com/"><img src="../../.github/images/readme/agents/grok.png" alt="Grok Build" height="36" /></a>
  <a href="https://z.ai/"><img src="../../.github/images/readme/agents/zcode.png" alt="ZCode" height="36" /></a>
  <br />
  <a href="https://antigravity.google/"><img src="../../.github/images/readme/agents/antigravity.png" alt="Antigravity" height="36" /></a>
  <a href="https://www.codebuddy.ai/"><img src="../../.github/images/readme/agents/codebuddy.png" alt="CodeBuddy" height="36" /></a>
  <a href="https://www.workbuddy.cn/"><img src="../../.github/images/readme/agents/workbuddy.png" alt="WorkBuddy" height="36" /></a>
  <a href="https://pi.dev/"><img src="../../.github/images/readme/agents/pi.png" alt="Pi" height="36" /></a>
  <a href="https://opencode.ai/"><img src="../../.github/images/readme/agents/opencode.png" alt="OpenCode" height="36" /></a>
  <br />
  <a href="https://github.com/deepseek-ai/deepseek-harness"><img src="../../.github/images/readme/agents/deepseek-harness.png" alt="DeepSeek Harness" height="36" /></a>
  <a href="https://kiro.dev/"><img src="../../.github/images/readme/agents/kiro.png" alt="Kiro" height="36" /></a>
  <a href="https://code.minimax.cn/"><img src="../../.github/images/readme/agents/minimax-code.png" alt="MiniMax Code" height="36" /></a>
  <a href="https://dev.meta.ai/docs/muse-code"><img src="../../.github/images/readme/agents/muse.png" alt="Muse Code" height="36" /></a>
  <a href="https://qoder.com/"><img src="../../.github/images/readme/agents/qoder.png" alt="Qoder" height="36" /></a>
</p>

<a id="features"></a>

## Funciones

<details>
<summary><strong>Pasa el trabajo entre agentes sin interrupciones</strong></summary>

**Cambia en cualquier momento el agente que ejecuta la misma conversación; el contexto se traspasa automáticamente.**

- Asigna cada tarea al agente más adecuado: uno diseña la arquitectura y otro se ocupa de los detalles.
- Si un agente agota su cuota, otro continúa el trabajo sin que tengas que repetir los requisitos.
- La conversación anterior viaja con el traspaso y el nuevo agente puede consultar turnos previos con las herramientas de historial integradas: de verdad continúa, no empieza de cero.

![Pasa el trabajo entre agentes sin interrupciones](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>Cuotas y uso de un vistazo</strong></summary>

**Controla cuotas, uso, horas de reinicio y versiones de los 15 agentes de programación compatibles en un solo lugar.**

- Ve la cuota restante y la hora de reinicio de cada agente, planifica tu trabajo y aprovecha cada token.
- Gestiona las versiones de los agentes en un solo lugar y actualízalos con un clic.
- Los agentes instalados y su estado de inicio de sesión se detectan automáticamente.
- **Varias cuentas para un mismo agente.** Añade cuentas de Codex, Claude Code o Grok Build desde la gestión de agentes de la app de escritorio. Elige la cuenta en el selector de agentes de la conversación. Cada cuenta tiene su propio inicio de sesión, sus propias sesiones y su propia cuota.

![Cuotas y uso de un vistazo](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>Revisión y corrección de código entre agentes</strong></summary>

**Pide a otro agente que revise el código recién modificado para detectar errores y fallos de diseño, o que haga un análisis de seguridad o rendimiento.**

- Distintos agentes y modelos revisan el trabajo con una mirada nueva, evitando los puntos ciegos de un solo agente dentro de una misma conversación.
- Los hallazgos se clasifican en prioridad alta, media y baja; elige los que quieras y empieza la corrección con un clic.
- La corrección vuelve al agente principal junto con el informe de revisión y los hallazgos elegidos, sin perder el contexto.

![Revisión y corrección de código entre agentes](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>Bifurca entre agentes y compara enfoques</strong></summary>

**Bifurca una nueva conversación desde cualquier turno y deja que otro agente pruebe otra idea, sin tocar la original.**

- Con worktrees, los cambios de código de cada enfoque quedan aislados entre sí.
- Haz que varios agentes resuelvan la misma tarea y quédate con la mejor versión.

![Bifurca entre agentes y compara enfoques](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>Gestión de Git que resulta familiar</strong></summary>

**Operaciones de Git muy parecidas a VS Code, para gestionar el Diff en la barra lateral como ya lo haces.**

- Preparar, quitar de preparación, descartar, ignorar, Commit y Commit & Push, con vista de árbol y de lista.
- Haz que cualquier agente redacte el mensaje de commit con un clic, en el idioma que elijas.

![Gestión de Git que resulta familiar](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>Descubre cómo ejecutar un proyecto y hazlo con un clic</strong></summary>

**dog.codes analiza cómo se ejecuta y depura un proyecto y convierte esos comandos y scripts en accesos de inicio con un clic.**

- Olvídate de memorizar el comando de inicio de cada proyecto o de abrir una terminal solo para lanzarlo: basta un clic.
- La salida se reúne en un solo lugar para consultarla cuando quieras.

![Descubre cómo ejecutar un proyecto y hazlo con un clic](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>Proyectos con varias carpetas</strong></summary>

**¿Frontend, backend y documentación en carpetas distintas? Entrégaselas todas al agente en una sola conversación.**

- Incluso los agentes sin soporte nativo para varias carpetas pueden trabajar en proyectos multicarpeta a través de dog.codes.

![Proyectos con varias carpetas](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>Uso por turno, con total claridad</strong></summary>

**Consulta el consumo de tokens, la ocupación de contexto, los aciertos de caché y el uso de caché de cada turno.**

- Entiende con detalle lo que consumieron la conversación actual y cada turno, y en qué se fueron tus tokens.

![Uso por turno, con total claridad](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>Ejecuta y administra agentes en tus hosts remotos</strong></summary>

**Mantén el código y los agentes en tus propios servidores. Conéctate por SSH y desarrolla a distancia desde el mismo espacio de trabajo de dog.codes.**

- Instala las CLI de agentes compatibles en el host con un clic y gestiona desde la interfaz sus versiones, actualizaciones, cuotas restantes y horas de reinicio.
- Explora visualmente los directorios del host y elige una carpeta para crear un proyecto, sin copiar el repositorio a tu equipo.
- Elige un agente que se ejecute en ese host, asígnale tareas y usa la interfaz de conversación habitual para seguir las respuestas en tiempo real, aprobar permisos y responder preguntas.
- Trabaja con archivos remotos, cambios de Git, revisiones de código, terminales y comandos de ejecución del proyecto desde la aplicación de escritorio.

![Instala agentes y administra cuotas y versiones en un host remoto](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

Usa el navegador, el escritorio o un simulador móvil. Los agentes compatibles pueden corregir errores y repetir las pruebas.

- El agente puede observar el escritorio, abrir aplicaciones y hacer clic, escribir y desplazarse por interfaces reales.
- Completa el ciclo de desarrollo: ejecuta el proyecto, reproduce el problema en la interfaz, corrige el código y vuelve a la aplicación para verificar el resultado.
- Controla la función con un interruptor global. Las acciones aparecen en la conversación; pulsa Esc para interrumpir la operación actual en primer plano.

Requiere CLI compatible y permisos del sistema. En Mac, Computer Use requiere macOS 13 o posterior. Pi local requiere la versión 0.99.0 o posterior.

</details>

<a id="getting-started"></a>

## Primeros pasos

Descarga el instalador para macOS (Apple silicon / Intel) o Windows x64 desde [Releases](https://github.com/owlfy-ai/dogcodes/releases). La aplicación para Linux está pendiente de pruebas en equipos reales; en Linux, o para compilarla tú mismo, ejecútala desde el código fuente. Instala **Rust 1.97.1**, **Node.js 22+**, **pnpm 11** y los [requisitos de Tauri para tu plataforma](https://v2.tauri.app/start/prerequisites/). Clona o descarga este repositorio y ejecuta estos comandos en su raíz:

```bash
pnpm install
pnpm desktop:dev
```

1. Instala y autentica al menos un agente compatible siguiendo sus instrucciones oficiales.
2. Abre dog.codes, conecta un agente disponible y añade las carpetas del proyecto.
3. Inicia una conversación, elige un agente y un modelo, y describe el trabajo.
4. Abre el panel de ejecución para descubrir comandos o revisa los cambios y solicita una revisión.

Las conversaciones, los análisis del proyecto, las revisiones y la generación de mensajes de commit utilizan la cuenta del agente seleccionado y pueden consumir su cuota.

<details>
<summary>Para contribuir al desarrollo</summary>

```bash
cargo test --workspace
pnpm check
```

`pnpm dev` abre una demostración de la interfaz en el navegador con datos simulados. Usa `pnpm desktop:dev` para agentes y comandos reales.

</details>

## Más información

Lee [CONTRIBUTING.md](../../CONTRIBUTING.md) antes de abrir un pull request e informa de los problemas de seguridad en privado según [SECURITY.md](../../SECURITY.md).

### Integración de agentes

dog.codes se conecta a cada agente mediante su interfaz de proceso local. ACP significa Agent Client Protocol; los agentes con otra interfaz nativa utilizan un controlador específico.

| Agente | Integración | Instalación compatible |
| --- | --- | --- |
| Codex | `app-server` nativo (JSON-RPC) | Cliente de escritorio + CLI |
| Claude Code | `stream-json` nativo | Cliente de escritorio + CLI |
| Kimi Code | ACP (`kimi acp`) | CLI |
| Grok Build | ACP (`grok agent stdio`) | CLI |
| ZCode | `app-server` nativo (`zcode.cjs` incluido) | Cliente de escritorio (CLI incluida) |
| Antigravity | `stream-json` nativo sin interfaz gráfica (`agy`) | CLI |
| CodeBuddy | ACP (`codebuddy --acp`) | CLI |
| WorkBuddy | ACP (`codebuddy --acp`, con inicio de sesión propio) | CLI (la de CodeBuddy) |
| Pi | RPC nativo (`pi --mode rpc`) | CLI |
| OpenCode | ACP (`opencode acp`) | Cliente de escritorio + CLI |
| DeepSeek Harness | ACP (`dsh --profile acp`) | Cliente de escritorio + CLI |
| Kiro | ACP (`kiro-cli acp`) | CLI |
| MiniMax Code | ACP (`mcode acp`) | CLI |
| Muse Code | ACP (`muse acp`) | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP (`qodercli --acp` / `qoderclicn --acp`) | Cliente de escritorio + CLI |

«Cliente de escritorio» significa reutilizar la CLI o el entorno sin interfaz gráfica que ese cliente incluye o instala, no automatizar su GUI. Debe estar instalado el entorno correspondiente; las rutas de detección y la disponibilidad varían según el sistema operativo y la versión. La detección automática del entorno incluido en OpenCode Desktop está implementada actualmente en Windows.

### Agradecimientos

Computer use utiliza [Cua Driver](https://github.com/trycua/cua), con licencia MIT, para consultar ventanas, tomar capturas e interactuar con el teclado y el ratón. Gracias al equipo de Cua y a sus colaboradores por su trabajo de automatización de escritorio de código abierto. La integración del controlador incluido admite actualmente Windows x64 y macOS; Linux está pendiente de pruebas en equipos reales.

Los iconos reutilizan los recursos incluidos en este repositorio; consulta su [procedencia y avisos](../../apps/desktop/src/assets/licenses/README.md). Los nombres y las marcas pertenecen a sus respectivos titulares.
