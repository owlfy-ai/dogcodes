<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# Um objetivo. Vários agentes.

Descreva o que quer criar. O dog.codes coordena os agentes nos seus computadores para planejar, programar, testar e revisar o código.

[Site oficial](https://dog.codes) · [Baixar](https://github.com/owlfy-ai/dogcodes/releases/latest) · [Ver demo](https://dog.codes/#workflow) · [Funcionalidades](#features) · [Primeiros passos](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <a href="../../.github/i18n/README.ja.md">日本語</a> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <a href="../../.github/i18n/README.es.md">Español</a> · <a href="../../.github/i18n/README.fr.md">Français</a> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <strong>Português (Brasil)</strong>

</div>

## Diga o que precisa e seus agentes trabalham em equipe

Os agentes pesquisam e desenvolvem em paralelo, revisam o código uns dos outros e testam a experiência no navegador, no computador e no celular.

> Deixe o aluno continuar a aula no computador ou no celular de onde parou no site. Ao reconectar, o celular não pode sobrescrever o progresso mais recente. Teste e aguarde minha aprovação antes de enviar o código e publicar o site.

[![Pesquisa → Decisão → Desenvolvimento → Revisão → Testes → Correção → Publicação](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

O Antigravity cria os controles do site, o Claude Code adapta o player do computador e o OpenCode cuida da sincronização offline. Após a revisão cruzada, o teste conjunto revela que o vídeo volta de 12:30 para 08:00 ao reconectar o celular. O OpenCode corrige e os três testes passam. Você aprova o envio e faz o merge para acionar a publicação do site.

| Desenvolva com vários agentes | dog.codes |
| --- | --- |
| **Troque de agente sem perder o fio** | Confira as cotas e os horários de renovação. Transfira a conversa e o histórico ao próximo agente. |
| **Experimente duas versões** | Bifurque a conversa e compare as mudanças em worktrees Git isoladas. |
| **Teste o aplicativo** | Agentes compatíveis testam no navegador, no desktop ou em um simulador móvel, corrigem e repetem os testes. |
| **Divida o trabalho entre máquinas** | Use @ para escolher um computador pareado ou abra um projeto por SSH. Acompanhe a compilação na conversa. |

## Agentes compatíveis

Conecte os agentes que você já usa. As 15 integrações abaixo estão implementadas; modelos, aprovações, dados de uso e recuperação variam conforme o agente e sua versão. Primeiro, instale e entre na conta de cada agente usando suas ferramentas oficiais.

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

## Recursos

<details>
<summary><strong>Passe o trabalho entre agentes sem interrupções</strong></summary>

**Troque a qualquer momento o agente que executa a mesma conversa; o contexto é repassado automaticamente.**

- Entregue cada tarefa ao agente mais adequado: um desenha a arquitetura, outro cuida dos detalhes.
- Quando um agente esgota a cota, outro continua o trabalho sem que você precise repetir os requisitos.
- A conversa anterior acompanha a passagem, e o novo agente pode consultar turnos anteriores pelas ferramentas de histórico integradas — ele realmente continua, em vez de recomeçar.

![Passe o trabalho entre agentes sem interrupções](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>Cotas e uso de relance</strong></summary>

**Acompanhe cotas, uso, horários de renovação e versões dos 15 agentes de programação compatíveis em um só lugar.**

- Veja a cota restante e o horário de renovação de cada agente, planeje seu trabalho e aproveite cada token.
- Gerencie as versões dos agentes em um só lugar e atualize com um clique.
- Os agentes instalados e o status de login são detectados automaticamente.
- **Várias contas para o mesmo agente.** Adicione contas do Codex, Claude Code ou Grok Build na área de gerenciamento de agentes do app para desktop. Escolha a conta no seletor de agentes da conversa. Cada conta tem seu próprio login, suas próprias sessões e sua própria cota.

![Cotas e uso de relance](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>Revisão e correção de código entre agentes</strong></summary>

**Peça a outro agente para revisar o código recém-alterado, encontrando bugs e falhas de design, ou para fazer uma análise de segurança ou desempenho.**

- Agentes e modelos diferentes revisam o trabalho uns dos outros com um olhar novo, evitando os pontos cegos de um único agente dentro de uma mesma conversa.
- Os achados são classificados em prioridade alta, média e baixa; escolha os que quiser e inicie a correção com um clique.
- A correção volta ao agente principal com o relatório de revisão e os achados escolhidos, sem perder o contexto.

![Revisão e correção de código entre agentes](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>Ramifique entre agentes e compare abordagens</strong></summary>

**Crie uma nova conversa a partir de qualquer turno e deixe outro agente tentar outra ideia, sem mexer na original.**

- Com worktrees, as alterações de código de cada abordagem ficam isoladas umas das outras.
- Peça a vários agentes que resolvam a mesma tarefa e fique com a melhor versão.

![Ramifique entre agentes e compare abordagens](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>Gerenciamento de Git com cara de familiar</strong></summary>

**Operações de Git bem próximas do VS Code, para gerenciar o Diff na barra lateral do jeito que você já faz.**

- Preparar, remover da preparação, descartar, ignorar, Commit e Commit & Push, com visualização em árvore e em lista.
- Peça a qualquer agente que escreva a mensagem de commit com um clique, no idioma que você escolher.

![Gerenciamento de Git com cara de familiar](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>Descubra como executar um projeto e rode com um clique</strong></summary>

**O dog.codes analisa como um projeto é executado e depurado e transforma esses comandos e scripts em atalhos clicáveis.**

- Chega de decorar o comando de início de cada projeto ou abrir um terminal só para isso — basta um clique.
- A saída fica reunida em um só lugar para você consultar quando quiser.

![Descubra como executar um projeto e rode com um clique](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>Projetos com várias pastas</strong></summary>

**Frontend, backend e documentação em pastas separadas? Entregue tudo ao agente em uma única conversa.**

- Mesmo agentes sem suporte nativo a várias pastas conseguem trabalhar em projetos multipasta pelo dog.codes.

![Projetos com várias pastas](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>Uso por turno, com toda a clareza</strong></summary>

**Veja o consumo de tokens, a ocupação de contexto, os acertos de cache e o uso de cache de cada turno.**

- Entenda em detalhe o que a conversa atual e cada turno consumiram, e para onde foram seus tokens.

![Uso por turno, com toda a clareza](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>Execute e gerencie agentes nos seus hosts remotos</strong></summary>

**Mantenha seu código e seus agentes nos seus próprios servidores. Conecte-se por SSH e desenvolva remotamente no mesmo espaço de trabalho do dog.codes.**

- Instale as CLIs de agentes compatíveis no host com um clique e gerencie versões instaladas, atualizações, cotas restantes e horários de renovação pela interface.
- Navegue visualmente pelos diretórios do host e escolha uma pasta para criar um projeto, sem copiar o repositório para o seu computador.
- Escolha um agente em execução nesse host, atribua tarefas e use a interface de conversa habitual para acompanhar respostas em tempo real, aprovar permissões e responder perguntas.
- Trabalhe com arquivos remotos, alterações do Git, revisões de código, terminais e comandos de execução do projeto pelo aplicativo desktop.

![Instale agentes e gerencie cotas e versões em um host remoto](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

Use o navegador, o desktop ou um simulador móvel. Agentes compatíveis podem corrigir falhas e repetir os testes.

- O agente pode observar a área de trabalho, abrir aplicativos e clicar, digitar e rolar em interfaces reais.
- Feche o ciclo de desenvolvimento: execute o projeto, reproduza o problema na interface, corrija o código e volte ao aplicativo para verificar o resultado.
- Controle o recurso com um interruptor global. As ações aparecem na conversa; pressione Esc para interromper a operação atual em primeiro plano.

Requer CLI compatível e permissões do sistema. No Mac, Computer Use exige macOS 13 ou posterior. Pi local exige a versão 0.99.0 ou posterior.

</details>

<a id="getting-started"></a>

## Primeiros passos

Baixe o instalador para macOS (Apple silicon / Intel) ou Windows x64 em [Releases](https://github.com/owlfy-ai/dogcodes/releases). O app para Linux aguarda testes em máquina real; no Linux, ou para compilar você mesmo, execute a partir do código-fonte. Instale **Rust 1.97.1**, **Node.js 22+**, **pnpm 11** e os [pré-requisitos do Tauri para sua plataforma](https://v2.tauri.app/start/prerequisites/). Clone ou baixe este repositório e execute na raiz:

```bash
pnpm install
npm run dev
```

1. Instale e autentique pelo menos um agente compatível seguindo as instruções oficiais.
2. Abra o dog.codes, conecte um agente disponível e adicione as pastas do projeto.
3. Inicie uma conversa, escolha agente e modelo e descreva o trabalho.
4. Abra o painel de execução para descobrir comandos ou examine as alterações e peça uma revisão.

Conversas, análises de projeto, revisões e geração de mensagens de commit usam a conta do agente selecionado e podem consumir sua cota.

<details>
<summary>Para contribuir com o desenvolvimento</summary>

```bash
cargo test --workspace
pnpm check
```

`npm run dev` e `pnpm dev` iniciam o aplicativo de desktop em desenvolvimento. Para ver só a interface no navegador, use `npm run dev:web`.

</details>

## Mais informações

Leia o [CONTRIBUTING.md](../../CONTRIBUTING.md) antes de abrir um pull request e relate problemas de segurança de forma privada conforme o [SECURITY.md](../../SECURITY.md).

### Integração dos agentes

dog.codes se conecta a cada agente por sua interface de processo local. ACP significa Agent Client Protocol; agentes com outra interface nativa usam um driver específico.

| Agente | Integração | Instalação compatível |
| --- | --- | --- |
| Codex | `app-server` nativo (JSON-RPC) | Cliente desktop + CLI |
| Claude Code | `stream-json` nativo | Cliente desktop + CLI |
| Kimi Code | ACP (`kimi acp`) | CLI |
| Grok Build | ACP (`grok agent stdio`) | CLI |
| ZCode | `app-server` nativo (`zcode.cjs` incluído) | Cliente desktop (CLI incluída) |
| Antigravity | `stream-json` nativo sem interface gráfica (`agy`) | CLI |
| CodeBuddy | ACP (`codebuddy --acp`) | CLI |
| WorkBuddy | ACP (`codebuddy --acp`, com login próprio) | CLI (a do CodeBuddy) |
| Pi | RPC nativo (`pi --mode rpc`) | CLI |
| OpenCode | ACP (`opencode acp`) | Cliente desktop + CLI |
| DeepSeek Harness | ACP (`dsh --profile acp`) | Cliente desktop + CLI |
| Kiro | ACP (`kiro-cli acp`) | CLI |
| MiniMax Code | ACP (`mcode acp`) | CLI |
| Muse Code | ACP (`muse acp`) | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP (`qodercli --acp` / `qoderclicn --acp`) | Cliente desktop + CLI |

“Cliente desktop” significa reutilizar a CLI ou o ambiente sem interface gráfica incluído ou instalado pelo cliente, e não automatizar sua interface gráfica. Esse ambiente precisa estar instalado; os caminhos de descoberta e a disponibilidade variam conforme o sistema operacional e a versão. A descoberta automática do ambiente incluído no OpenCode Desktop está implementada atualmente no Windows.

### Agradecimentos

Computer use utiliza o [Cua Driver](https://github.com/trycua/cua), sob licença MIT, para ler janelas, capturar telas e interagir com teclado e mouse. Agradecemos à equipe Cua e aos colaboradores pelo trabalho de automação desktop de código aberto. A integração do driver incluído oferece suporte atualmente a Windows x64 e macOS; Linux aguarda testes em máquina real.

Os ícones reutilizam os recursos já presentes neste repositório; veja a [origem e os avisos](../../apps/desktop/src/assets/licenses/README.md). Nomes de produtos e marcas pertencem aos respectivos titulares.
