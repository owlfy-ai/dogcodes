<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# Ein Ziel. Viele Agents.

Beschreibe dein Vorhaben. dog.codes verteilt Planung, Umsetzung, Tests und Code-Reviews auf die Coding-Agents deiner Rechner.

[Website](https://dog.codes) · [Download](https://github.com/owlfy-ai/dogcodes/releases/latest) · [Demo ansehen](https://dog.codes/#workflow) · [Funktionen](#features) · [Smartphone-Fernsteuerung](#phone) · [Erste Schritte](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <a href="../../.github/i18n/README.ja.md">日本語</a> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <a href="../../.github/i18n/README.es.md">Español</a> · <a href="../../.github/i18n/README.fr.md">Français</a> · <strong>Deutsch</strong> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## Vom Auftrag zum bestandenen Test

Teile dem Bot deinen Wunsch per Sprache oder Text mit. Er findet das Projekt, startet unabhängige Aufgaben parallel und übergibt die Ergebnisse an den nächsten Agent.

> Exportiere nur gefilterte Bestellungen als CSV. Teste den Download und prüfe den Code.

[![Export umsetzen → Download testen + Code prüfen → Filter korrigieren → Erneut testen](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Claude Code erstellt den Export. Während Kimi den Code prüft, entdeckt Codex zusätzliche Zeilen. Der Bot gibt den Fall an Claude Code zurück. Codex gleicht die korrigierte Datei mit der gefilterten Liste ab.

**[Vorschau auf main · Selbst bauen](#getting-started)**

| Ablauf | dog.codes |
| --- | --- |
| **Rechner verbinden** | Kopple vertraute Rechner im LAN und wähle mit @ einen Rechner, ein Projekt oder einen Agent aus. Antworten landen im selben Chat. SSH-Projekte werden einzeln geteilt. |
| **Direkt in der App testen** | Teste im Browser, auf dem Desktop oder im mobilen Simulator. Unterstützte Agents können Fehler korrigieren und Tests wiederholen. |
| **Fortschritt steuern** | Verfolge parallele Aufgaben, pausiere sie und sieh, warum ein Schritt wiederholt wird. Bei erschöpftem Kontingent kann ein autorisierter Agent übernehmen. |

## Unterstützte Agenten

Verbinde die Agenten, die du bereits nutzt. Die folgenden 15 Integrationen sind implementiert. Modelle, Freigaben, Verbrauchsdaten und Wiederaufnahme hängen vom Agenten und seiner Version ab. Installiere den jeweiligen Agenten zuerst über seine offiziellen Werkzeuge und melde dich dort an.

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

## Funktionen

![Alles an einem Ort](../images/readme/en/overview.png)

<details>
<summary><strong>Arbeit nahtlos zwischen Agenten übergeben</strong></summary>

**Wechsle jederzeit den Agenten, der dieselbe Unterhaltung ausführt; der Kontext wird automatisch übergeben.**

- Gib jede Aufgabe dem passenden Agenten: Einer entwirft die Architektur, ein anderer kümmert sich um die Details.
- Ist das Kontingent eines Agenten aufgebraucht, übernimmt ein anderer – ohne dass du die Anforderungen wiederholen musst.
- Die bisherige Unterhaltung wird mitgegeben, und der neue Agent kann frühere Runden über die integrierten Verlaufswerkzeuge nachschlagen – er macht wirklich weiter, statt neu anzufangen.

![Arbeit nahtlos zwischen Agenten übergeben](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>Kontingente und Verbrauch auf einen Blick</strong></summary>

**Kontingente, Verbrauch, Rücksetzzeiten und Versionen aller 15 unterstützten Coding-Agenten an einem Ort.**

- Sieh das Restkontingent und die Rücksetzzeit jedes Agenten, plane deine Arbeit danach und nutze jedes Token.
- Verwalte die Versionen der Agenten zentral und aktualisiere sie mit einem Klick.
- Installierte Agenten und ihr Anmeldestatus werden automatisch erkannt.
- **Mehrere Konten für denselben Agent.** Füge Konten für Codex, Claude Code oder Grok Build in der Agent-Verwaltung der Desktop-App hinzu. Wähle das Konto in der Agent-Auswahl der Unterhaltung. Jedes Konto hat seine eigene Anmeldung, seine eigenen Sitzungen und sein eigenes Kontingent.

![Kontingente und Verbrauch auf einen Blick](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>Code-Review und Korrektur über Agenten hinweg</strong></summary>

**Lass einen anderen Agenten den gerade geänderten Code prüfen, um Fehler und Designmängel zu finden, oder eine Sicherheits- bzw. Performance-Analyse durchführen.**

- Verschiedene Agenten und Modelle prüfen einander mit frischem Blick und vermeiden so die blinden Flecken eines einzelnen Agenten in einer Unterhaltung.
- Befunde werden nach hoher, mittlerer und niedriger Priorität eingestuft; wähle die gewünschten aus und starte die Korrektur mit einem Klick.
- Die Korrektur geht samt Review-Bericht und ausgewählten Befunden an den Haupt-Agenten zurück – der Kontext bleibt erhalten.

![Code-Review und Korrektur über Agenten hinweg](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>Über Agenten hinweg verzweigen und Ansätze vergleichen</strong></summary>

**Verzweige aus jeder beliebigen Runde eine neue Unterhaltung und lass einen anderen Agenten eine andere Idee ausprobieren – das Original bleibt unberührt.**

- Mit Worktrees bleiben die Codeänderungen der einzelnen Ansätze voneinander getrennt.
- Lass mehrere Agenten dieselbe Aufgabe lösen und übernimm die beste Version.

![Über Agenten hinweg verzweigen und Ansätze vergleichen](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>Git-Verwaltung, die sich vertraut anfühlt</strong></summary>

**Git-Bedienung eng an VS Code angelehnt – verwalte den Diff in der Seitenleiste so, wie du es gewohnt bist.**

- Stagen, Unstagen, Verwerfen, Ignorieren, Commit und Commit & Push, mit Baum- und Listenansicht.
- Lass einen beliebigen Agenten die Commit-Nachricht mit einem Klick schreiben – in der Sprache deiner Wahl.

![Git-Verwaltung, die sich vertraut anfühlt](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>Herausfinden, wie ein Projekt läuft – und es mit einem Klick starten</strong></summary>

**dog.codes analysiert, wie ein Projekt ausgeführt und debuggt wird, und macht aus diesen Befehlen und Skripten anklickbare Starteinträge.**

- Kein Merken der Startbefehle jedes Projekts mehr und kein Terminal nur zum Starten – ein Klick genügt.
- Die Ausgabe wird an einem Ort gesammelt und ist jederzeit einsehbar.

![Herausfinden, wie ein Projekt läuft – und es mit einem Klick starten](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>Projekte mit mehreren Ordnern</strong></summary>

**Frontend, Backend und Doku in getrennten Ordnern? Übergib sie dem Agenten gemeinsam in einer Unterhaltung.**

- Auch Agenten ohne native Unterstützung für mehrere Ordner können über dog.codes an solchen Projekten arbeiten.

![Projekte mit mehreren Ordnern](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>Verbrauch pro Runde, glasklar</strong></summary>

**Sieh für jede Runde Token-Verbrauch, Kontextbelegung, Cache-Treffer und Cache-Nutzung.**

- Verstehe genau, was die aktuelle Unterhaltung und jede Runde verbraucht haben und wofür deine Tokens draufgingen.

![Verbrauch pro Runde, glasklar](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>Agenten auf deinen Remote-Hosts ausführen und verwalten</strong></summary>

**Code und Agenten bleiben auf deinen eigenen Servern. Verbinde dich per SSH und entwickle remote im selben dog.codes-Arbeitsbereich.**

- Installiere unterstützte Agenten-CLIs mit einem Klick auf dem Host und verwalte installierte Versionen, Updates, verbleibende Kontingente und Rücksetzzeiten in der Oberfläche.
- Durchsuche die Verzeichnisse des Hosts grafisch und wähle einen Ordner als Projekt aus, ohne das Repository auf deinen Computer zu kopieren.
- Wähle einen Agenten auf diesem Host, erteile ihm Aufgaben und nutze die vertraute Gesprächsoberfläche für gestreamte Antworten, Berechtigungsfreigaben und Rückfragen.
- Arbeite vom Desktop aus mit Remote-Dateien, Git-Änderungen, Code-Reviews, Terminals und Befehlen zum Starten des Projekts.

![Agenten auf einem Remote-Host installieren sowie Kontingente und Versionen verwalten](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

Teste im Browser, auf dem Desktop oder im mobilen Simulator. Unterstützte Agents können Fehler korrigieren und Tests wiederholen.

- Der Agent kann den Desktop beobachten, Apps öffnen und in echten Oberflächen klicken, tippen und scrollen.
- Schließe den Entwicklungszyklus: Projekt starten, den Fehler in der Oberfläche reproduzieren, den Code korrigieren und das Ergebnis anschließend in der App überprüfen.
- Ein globaler Schalter steuert die Funktion. Computeraktionen erscheinen im Gespräch; mit Esc unterbrichst du den aktuellen Vorgang im Vordergrund.

Kompatible CLI und Systemrechte erforderlich. Computer Use benötigt auf dem Mac mindestens macOS 13, lokales Pi mindestens Version 0.99.0.

</details>

<a id="phone"></a>

## Steuere deine Agents vom Smartphone aus

**Lass den Laptop zu Hause. Deine Agents arbeiten auf deinem Computer weiter, während dein Smartphone das Kommando behält.**

Koppel ein Smartphone einmal und erledige alles Folgende von überall. Dein Code und deine Agents bleiben auf deinem Computer.

![Steuere deine Agents vom Smartphone aus](../images/readme/en/phone-remote.png)

<details>
<summary><strong>Mobil</strong></summary>

- **Gespräche fortsetzen oder neu starten.** Nimm jedes Gespräch von deinem Computer wieder auf oder starte ein neues: Agent, Modell und Denkaufwand wählen, die Ausgabe live mitverfolgen und Sitzungen suchen, anheften, archivieren oder verzweigen.

  ![Gespräche fortsetzen oder neu starten](../images/readme/en/switch-agent-phone.png)

- **Freigeben und antworten.** Berechtigungsanfragen und Rückfragen der Agents erreichen dein Smartphone mit Push-Benachrichtigungen; ein Tipp, und der Agent macht weiter. Jede Freigabe wird mit dem ursprünglichen Lauf auf deinem Computer abgeglichen.

  ![Freigeben und antworten](../images/readme/en/permissions.png)

- **Prüfen und committen.** Sieh die Änderungen in jedem Projektordner, stage Dateien, lass einen Agent die Commit-Nachricht schreiben und committe, pushe, pulle oder synchronisiere dann. Durchsuche den Commit-Verlauf und vergleiche Branches schreibgeschützt.

  ![Prüfen und committen](../images/readme/en/git-changes-phone.png)

- **Projekte aus den Ordnern deines PCs hinzufügen.** Durchsuche die Ordner deines Computers und füge einen als Projekt hinzu, ohne dich wieder an den Schreibtisch zu setzen.

  ![Projekte aus den Ordnern deines PCs hinzufügen](../images/readme/en/add-project.png)

- **Befehle im Terminal deines PCs ausführen.** Öffne Terminals in jedem Projektordner und arbeite in der echten Shell deines Computers.

  ![Befehle im Terminal deines PCs ausführen](../images/readme/en/terminal.png)

- **Projekt starten, auf dem Smartphone ansehen.** Starte die Startpunkte auf deinem Computer und öffne die laufende Web-App direkt auf dem Smartphone.

  ![Projekt starten, auf dem Smartphone ansehen](../images/readme/en/run-project-phone.png)

- **Remote-Desktop bei Bedarf.** Sieh dir den Bildschirm deines Computers an und tippe, ziehe, scrolle, zoome per Pinch, gib Text ein oder füge Text und Bilder ein – mit einer Qualität, die sich dem Netzwerk anpasst.

![Remote-Desktop bei Bedarf](../images/readme/en/remote-desktop.png)

### So verbindet es sich

- Einmal einen QR-Code scannen, ein Konto ist nicht nötig. Die Verbindung ist Ende-zu-Ende-verschlüsselt. Koppel mehrere Computer, sieh, welche online sind, und widerrufe ein Smartphone jederzeit in der Desktop-App.
- Das Smartphone verbindet sich direkt, wenn es kann, und weicht sonst auf den dog.codes-Relay-Dienst aus, der nur verschlüsselten Datenverkehr weiterleitet.
- Dein Computer bleibt eingeschaltet, mit dog.codes geöffnet oder minimiert. Solange Arbeit oder eine Remote-Sitzung aktiv ist, kann dog.codes den automatischen Ruhezustand des Computers verhindern; das lässt sich abschalten.
- Remote-Desktop funktioniert mit macOS- und Windows-Computern (Linux mit X11 und Wayland wartet noch auf Tests auf echter Hardware); dein Betriebssystem fragt die benötigten Bildschirm- und Eingabeberechtigungen ab.

</details>

<a id="getting-started"></a>

## Erste Schritte

Lade das Installationsprogramm für macOS (Apple Silicon / Intel) oder Windows x64 unter [Releases](https://github.com/owlfy-ai/dogcodes/releases) herunter. Die Linux-App wartet noch auf Tests auf echter Hardware; unter Linux oder für einen eigenen Build startest du die App aus dem Quellcode. Installiere **Rust 1.97.1**, **Node.js 22+**, **pnpm 11** und die [Tauri-Voraussetzungen für deine Plattform](https://v2.tauri.app/start/prerequisites/). Klone dieses Repository oder lade es herunter und führe im Hauptverzeichnis aus:

```bash
pnpm install
pnpm desktop:dev
```

1. Installiere mindestens einen unterstützten Agenten nach offizieller Anleitung und melde dich an.
2. Öffne dog.codes, verbinde einen verfügbaren Agenten und füge Projektordner hinzu.
3. Starte ein Gespräch, wähle Agent und Modell und beschreibe die Aufgabe.
4. Öffne den Ausführungsbereich, um Projektbefehle zu finden, oder prüfe Änderungen und starte ein Review.
5. Um deine Agents vom Smartphone aus zu steuern, öffne in der Desktop-App **Smartphone verbinden** und scanne den Kopplungscode mit der Smartphone-App.

Gespräche, Projektanalysen, Reviews und die Erstellung von Commit-Nachrichten verwenden das Konto des gewählten Agenten und können dessen Kontingent verbrauchen.

<details>
<summary>An der Entwicklung mitarbeiten</summary>

```bash
cargo test --workspace
pnpm check
```

`pnpm dev` startet eine Browser-Demo mit simulierten Daten. Für echte Agenten und Projektbefehle verwende `pnpm desktop:dev`.

</details>

## Weitere Informationen

Lies vor einem Pull Request [CONTRIBUTING.md](../../CONTRIBUTING.md); Sicherheitslücken meldest du vertraulich wie in [SECURITY.md](../../SECURITY.md) beschrieben.

### Agenten-Anbindung

dog.codes verbindet sich über die lokale Prozessschnittstelle mit jedem Agenten. ACP steht für Agent Client Protocol; Agenten mit einer anderen nativen Schnittstelle erhalten einen eigenen Treiber.

| Agent | Anbindung | Unterstützte Installation |
| --- | --- | --- |
| Codex | Natives `app-server` (JSON-RPC) | Desktop-Client + CLI |
| Claude Code | Natives `stream-json` | Desktop-Client + CLI |
| Kimi Code | ACP (`kimi acp`) | CLI |
| Grok Build | ACP (`grok agent stdio`) | CLI |
| ZCode | Natives `app-server` (mitgeliefertes `zcode.cjs`) | Desktop-Client (mitgelieferte CLI) |
| Antigravity | Natives `stream-json` ohne grafische Oberfläche (`agy`) | CLI |
| CodeBuddy | ACP (`codebuddy --acp`) | CLI |
| WorkBuddy | ACP (`codebuddy --acp`, eigene Anmeldung) | CLI (von CodeBuddy) |
| Pi | Natives RPC (`pi --mode rpc`) | CLI |
| OpenCode | ACP (`opencode acp`) | Desktop-Client + CLI |
| DeepSeek Harness | ACP (`dsh --profile acp`) | Desktop-Client + CLI |
| Kiro | ACP (`kiro-cli acp`) | CLI |
| MiniMax Code | ACP (`mcode acp`) | CLI |
| Muse Code | ACP (`muse acp`) | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP (`qodercli --acp` / `qoderclicn --acp`) | Desktop-Client + CLI |

„Desktop-Client“ bedeutet, die vom Client mitgelieferte oder installierte CLI bzw. Laufzeit ohne grafische Oberfläche zu verwenden, nicht seine Oberfläche zu automatisieren. Die entsprechende Laufzeit muss installiert sein; Erkennungspfade und Verfügbarkeit hängen von Betriebssystem und Version ab. Die automatische Erkennung der mit OpenCode Desktop gelieferten Laufzeit ist derzeit unter Windows implementiert.

### Danksagung

Computer use nutzt den MIT-lizenzierten [Cua Driver](https://github.com/trycua/cua) zum Auslesen von Fenstern, für Screenshots sowie für Maus- und Tastatureingaben. Vielen Dank an das Cua-Team und die Mitwirkenden für ihre quelloffene Desktop-Automatisierung. Die Integration des mitgelieferten Treibers unterstützt derzeit Windows x64 und macOS; Linux wartet noch auf Tests auf echter Hardware.

Die Agenten-Icons stammen aus den bereits vorhandenen Ressourcen dieses Repositorys; siehe [Herkunft und Hinweise](../../apps/desktop/src/assets/licenses/README.md). Produktnamen und Marken gehören ihren jeweiligen Inhabern.
