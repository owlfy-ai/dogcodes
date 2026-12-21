<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# Un objectif. Plusieurs agents.

Décrivez la fonctionnalité. dog.codes coordonne vos agents sur vos ordinateurs pour planifier, coder, tester et relire les changements.

[Site web](https://dog.codes) · [Télécharger](https://github.com/owlfy-ai/dogcodes/releases/latest) · [Voir la démo](https://dog.codes/#workflow) · [Fonctionnalités](#features) · [Pilotage mobile](#phone) · [Premiers pas](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <a href="../../.github/i18n/README.ja.md">日本語</a> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <a href="../../.github/i18n/README.es.md">Español</a> · <strong>Français</strong> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## De la demande au test réussi

Décrivez votre demande au Bot par écrit ou à voix haute. Il trouve le projet, lance les tâches indépendantes en parallèle et transmet les résultats à l’agent suivant.

> Ajoute un export CSV des commandes filtrées. Vérifie le téléchargement et relis le code.

[![Créer l’export → Tester le fichier + Relire le code → Corriger le filtre → Vérifier le CSV](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Claude Code réalise l’export. Pendant la revue de Kimi, Codex repère des lignes en trop. Le Bot renvoie le cas à Claude Code pour correction, puis Codex compare le CSV à la liste filtrée.

**[Aperçu sur main · Compiler les sources](#getting-started)**

| Orchestration | dog.codes |
| --- | --- |
| **Reliez vos machines** | Associez vos ordinateurs de confiance sur le réseau local. Citez une machine, un projet ou un agent avec @ pour obtenir la réponse ici. Partagez les projets SSH séparément. |
| **Testez dans l’application** | Utilisez le navigateur, le bureau ou un simulateur mobile. Les agents compatibles peuvent corriger les erreurs et répéter les tests. |
| **Gardez la main** | Suivez, suspendez et reprenez les tâches en parallèle. Consultez la cause des reprises. Au bout du quota, un agent autorisé peut prendre le relais. |

## Agents pris en charge

Connectez les agents que vous utilisez déjà. Les 15 intégrations ci-dessous sont implémentées ; les modèles, autorisations, données de consommation et fonctions de reprise varient selon l’agent et sa version. Installez chaque agent et connectez-vous avec ses outils officiels.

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

## Fonctionnalités

![Tout votre travail au même endroit](../images/readme/en/overview.png)

<details>
<summary><strong>Passez le relais entre agents sans interruption</strong></summary>

**Changez à tout moment l'agent qui exécute la même conversation ; le contexte est transmis automatiquement.**

- Confiez chaque tâche à l'agent le plus adapté : l'un conçoit l'architecture, un autre s'occupe des détails.
- Quand un agent a épuisé son quota, un autre reprend le travail sans que vous ayez à répéter les exigences.
- La conversation précédente accompagne le relais, et le nouvel agent peut consulter les échanges antérieurs grâce aux outils d'historique intégrés : il continue vraiment au lieu de repartir de zéro.

![Passez le relais entre agents sans interruption](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>Quotas et consommation en un coup d'œil</strong></summary>

**Suivez quotas, consommation, heures de réinitialisation et versions des 15 agents de code pris en charge, au même endroit.**

- Voyez le quota restant et l'heure de réinitialisation de chaque agent, planifiez votre travail et faites compter chaque token.
- Gérez les versions des agents au même endroit et mettez-les à jour en un clic.
- Les agents installés et leur état de connexion sont détectés automatiquement.
- **Plusieurs comptes pour un même agent.** Ajoutez des comptes Codex, Claude Code ou Grok Build depuis la gestion des agents dans l’application de bureau. Choisissez le compte dans le sélecteur d’agents de la conversation. Chaque compte a sa propre connexion, ses propres sessions et son propre quota.

![Quotas et consommation en un coup d'œil](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>Revue et correction de code entre agents</strong></summary>

**Demandez à un autre agent de relire le code qui vient d'être modifié pour repérer bugs et défauts de conception, ou de mener une analyse de sécurité ou de performance.**

- Des agents et des modèles différents se relisent avec un regard neuf, évitant les angles morts d'un agent unique dans une même conversation.
- Les constats sont classés par priorité haute, moyenne et basse ; sélectionnez ceux qui vous intéressent et lancez la correction en un clic.
- La correction revient à l'agent principal avec le rapport de revue et les constats choisis, sans rupture de contexte.

![Revue et correction de code entre agents](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>Bifurquez d'un agent à l'autre et comparez les approches</strong></summary>

**Créez une nouvelle conversation à partir de n'importe quel tour et laissez un autre agent essayer une autre idée, sans toucher à l'originale.**

- Avec les worktrees, les modifications de code de chaque approche restent isolées les unes des autres.
- Faites traiter la même tâche par plusieurs agents, puis gardez la meilleure version.

![Bifurquez d'un agent à l'autre et comparez les approches](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>Une gestion Git qui vous est familière</strong></summary>

**Des opérations Git très proches de VS Code, pour gérer le Diff dans la barre latérale comme d'habitude.**

- Indexer, désindexer, annuler, ignorer, Commit et Commit & Push, avec vues arborescente et en liste.
- Faites rédiger le message de commit par n'importe quel agent en un clic, dans la langue de votre choix.

![Une gestion Git qui vous est familière](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>Découvrez comment lancer un projet, puis lancez-le en un clic</strong></summary>

**dog.codes analyse la façon dont un projet s'exécute et se débogue, et transforme ces commandes et scripts en entrées de lancement cliquables.**

- Plus besoin de retenir la commande de démarrage de chaque projet ni d'ouvrir un terminal juste pour le lancer : un clic suffit.
- La sortie est regroupée au même endroit, consultable à tout moment.

![Découvrez comment lancer un projet, puis lancez-le en un clic](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>Projets multi-dossiers</strong></summary>

**Frontend, backend et documentation dans des dossiers séparés ? Confiez-les tous à l'agent dans une seule conversation.**

- Même les agents sans prise en charge native du multi-dossier peuvent travailler sur des projets multi-dossiers grâce à dog.codes.

![Projets multi-dossiers](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>Consommation par tour, en toute clarté</strong></summary>

**Consultez la consommation de tokens, l'occupation du contexte, les succès de cache et l'utilisation du cache de chaque tour.**

- Comprenez précisément ce qu'ont consommé la conversation en cours et chaque tour, et où sont passés vos tokens.

![Consommation par tour, en toute clarté](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>Exécutez et gérez vos agents sur des hôtes distants</strong></summary>

**Gardez votre code et vos agents sur vos propres serveurs. Connectez-vous en SSH et développez à distance depuis le même espace de travail dog.codes.**

- Installez en un clic les CLI d’agents compatibles sur l’hôte, puis gérez leurs versions, mises à jour, quotas restants et heures de réinitialisation dans l’interface.
- Parcourez visuellement les répertoires de l’hôte et choisissez un dossier pour créer un projet, sans copier le dépôt sur votre ordinateur.
- Choisissez un agent exécuté sur cet hôte, confiez-lui des tâches et retrouvez l’interface de conversation habituelle pour suivre les réponses en continu, approuver les autorisations et répondre aux questions.
- Utilisez les fichiers distants, les modifications Git, les revues de code, les terminaux et les commandes de lancement du projet depuis l’application de bureau.

![Installez des agents et gérez leurs quotas et versions sur un hôte distant](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

Utilisez le navigateur, le bureau ou un simulateur mobile. Les agents compatibles peuvent corriger les erreurs et répéter les tests.

- L’agent peut observer le bureau, ouvrir des applications, cliquer, saisir du texte et faire défiler de vraies interfaces.
- Bouclez le cycle de développement : lancez le projet, reproduisez le problème dans l’interface, corrigez le code, puis revenez dans l’application pour vérifier le résultat.
- Un interrupteur global contrôle la fonction. Les actions apparaissent dans la conversation ; Échap interrompt l’opération en cours au premier plan.

CLI compatible et autorisations système requises. Sur Mac, Computer Use nécessite macOS 13 ou ultérieur. Pi en local nécessite la version 0.99.0 ou ultérieure.

</details>

<a id="phone"></a>

## Pilotez vos agents depuis votre téléphone

**Laissez le portable à la maison. Vos agents continuent de travailler sur votre ordinateur pendant que votre téléphone garde la main.**

Appairez un téléphone une seule fois et faites tout ce qui suit de n’importe où. Votre code et vos agents restent sur votre ordinateur.

![Pilotez vos agents depuis votre téléphone](../images/readme/en/phone-remote.png)

<details>
<summary><strong>Mobile</strong></summary>

- **Reprenez ou démarrez des conversations.** Reprenez n’importe quelle conversation de votre ordinateur ou lancez-en une nouvelle : choisissez l’agent, le modèle et le niveau de raisonnement, suivez la sortie en direct, puis recherchez, épinglez, archivez ou bifurquez des sessions.

  ![Reprenez ou démarrez des conversations](../images/readme/en/switch-agent-phone.png)

- **Approuvez et répondez.** Les demandes d’autorisation et les questions des agents arrivent sur votre téléphone avec des notifications push ; un appui et l’agent continue. Chaque approbation est vérifiée par rapport à l’exécution d’origine sur votre ordinateur.

  ![Approuvez et répondez](../images/readme/en/permissions.png)

- **Relisez et validez.** Consultez les changements de chaque dossier du projet, indexez des fichiers, faites écrire le message de commit par un agent, puis validez, poussez, tirez ou synchronisez. Parcourez l’historique des commits et comparez des branches en lecture seule.

  ![Relisez et validez](../images/readme/en/git-changes-phone.png)

- **Ajoutez des projets depuis votre PC.** Parcourez les dossiers de votre ordinateur et ajoutez-en un comme projet sans retourner à votre bureau.

  ![Ajoutez des projets depuis votre PC](../images/readme/en/add-project.png)

- **Exécutez des commandes dans le terminal de votre PC.** Ouvrez des terminaux dans n’importe quel dossier du projet et travaillez dans le vrai shell de votre ordinateur.

  ![Exécutez des commandes dans le terminal de votre PC](../images/readme/en/terminal.png)

- **Lancez le projet, voyez-le sur votre téléphone.** Démarrez les entrées de lancement sur votre ordinateur et ouvrez l’app web en cours d’exécution directement sur le téléphone.

  ![Lancez le projet, voyez-le sur votre téléphone](../images/readme/en/run-project-phone.png)

- **Bureau à distance au besoin.** Affichez l’écran de votre ordinateur et touchez, glissez, faites défiler, pincez, saisissez ou collez du texte et des images, avec une qualité qui s’adapte au réseau.

![Bureau à distance au besoin](../images/readme/en/remote-desktop.png)

### Comment ça se connecte

- Un seul scan de QR code, sans compte. La liaison est chiffrée de bout en bout. Appairez plusieurs ordinateurs, voyez lesquels sont en ligne et révoquez un téléphone à tout moment depuis l’app de bureau.
- Le téléphone se connecte directement quand c’est possible, sinon il passe par le service de relais dog.codes, qui ne fait que transmettre du trafic chiffré.
- Votre ordinateur reste allumé avec dog.codes ouvert ou réduit. Tant qu’un travail ou une session à distance est actif, dog.codes peut empêcher la mise en veille automatique ; vous pouvez le désactiver.
- Le bureau à distance fonctionne avec les ordinateurs macOS et Windows (Linux avec X11 et Wayland est en attente de tests sur machine réelle) ; votre système d’exploitation demande les autorisations d’écran et de saisie nécessaires.

</details>

<a id="getting-started"></a>

## Premiers pas

Téléchargez l’installateur pour macOS (Apple silicon / Intel) ou Windows x64 depuis les [Releases](https://github.com/owlfy-ai/dogcodes/releases). L’application Linux est en attente de tests sur machine réelle ; sous Linux, ou pour la compiler vous-même, lancez-la depuis les sources. Installez **Rust 1.97.1**, **Node.js 22+**, **pnpm 11** et les [prérequis Tauri de votre plateforme](https://v2.tauri.app/start/prerequisites/). Clonez ou téléchargez ce dépôt, puis exécutez à sa racine :

```bash
pnpm install
pnpm desktop:dev
```

1. Installez au moins un agent compatible et connectez-vous selon sa procédure officielle.
2. Ouvrez dog.codes, connectez un agent disponible et ajoutez vos dossiers de projet.
3. Créez une conversation, sélectionnez l’agent et le modèle, puis décrivez le travail.
4. Ouvrez le panneau d’exécution pour trouver les commandes, ou examinez les changements et lancez une revue.
5. Pour piloter vos agents depuis un téléphone, ouvrez **Connecter le téléphone** dans l’app de bureau et scannez le code d’appairage avec l’app mobile.

Les conversations, analyses de projet, revues et générations de messages de commit utilisent le compte de l’agent sélectionné et peuvent consommer son quota.

<details>
<summary>Contribuer au développement</summary>

```bash
cargo test --workspace
pnpm check
```

`pnpm dev` ouvre une démo de l’interface dans le navigateur avec des données simulées. Utilisez `pnpm desktop:dev` pour les agents et commandes réels.

</details>

## En savoir plus

Lisez [CONTRIBUTING.md](../../CONTRIBUTING.md) avant d’ouvrir une pull request ; signalez les failles de sécurité en privé comme indiqué dans [SECURITY.md](../../SECURITY.md).

### Intégration des agents

dog.codes se connecte à chaque agent par son interface de processus local. ACP signifie Agent Client Protocol ; les agents disposant d’une autre interface native utilisent un pilote dédié.

| Agent | Intégration | Installation prise en charge |
| --- | --- | --- |
| Codex | `app-server` natif (JSON-RPC) | Client de bureau + CLI |
| Claude Code | `stream-json` natif | Client de bureau + CLI |
| Kimi Code | ACP (`kimi acp`) | CLI |
| Grok Build | ACP (`grok agent stdio`) | CLI |
| ZCode | `app-server` natif (`zcode.cjs` intégré) | Client de bureau (CLI intégrée) |
| Antigravity | `stream-json` natif sans interface graphique (`agy`) | CLI |
| CodeBuddy | ACP (`codebuddy --acp`) | CLI |
| WorkBuddy | ACP (`codebuddy --acp`, avec sa propre connexion) | CLI (celle de CodeBuddy) |
| Pi | RPC natif (`pi --mode rpc`) | CLI |
| OpenCode | ACP (`opencode acp`) | Client de bureau + CLI |
| DeepSeek Harness | ACP (`dsh --profile acp`) | Client de bureau + CLI |
| Kiro | ACP (`kiro-cli acp`) | CLI |
| MiniMax Code | ACP (`mcode acp`) | CLI |
| Muse Code | ACP (`muse acp`) | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP (`qodercli --acp` / `qoderclicn --acp`) | Client de bureau + CLI |

« Client de bureau » signifie réutiliser la CLI ou l’environnement sans interface graphique fourni ou installé par ce client, et non automatiser son interface graphique. Cet environnement doit être installé ; les chemins de détection et la disponibilité varient selon le système d’exploitation et la version. La détection automatique de l’environnement intégré à OpenCode Desktop est actuellement implémentée sous Windows.

### Remerciements

Computer use s’appuie sur [Cua Driver](https://github.com/trycua/cua), sous licence MIT, pour lire les fenêtres, prendre des captures d’écran et interagir avec le clavier et la souris. Merci à l’équipe Cua et aux contributeurs pour leur travail d’automatisation du bureau en open source. L’intégration du pilote fourni prend actuellement en charge Windows x64 et macOS ; Linux est en attente de tests sur machine réelle.

Les icônes reprennent les ressources déjà présentes dans le dépôt ; voir leur [provenance et les mentions associées](../../apps/desktop/src/assets/licenses/README.md). Les noms et marques appartiennent à leurs titulaires respectifs.
