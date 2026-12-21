<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# 目標は一つ。チームで開発。

作りたいものを伝えるだけ。dog.codes が複数のパソコンのエージェントに計画、実装、テスト、レビューを割り振ります。

[公式サイト](https://dog.codes) · [ダウンロード](https://github.com/owlfy-ai/dogcodes/releases/latest) · [デモを見る](https://dog.codes/#workflow) · [機能](#features) · [スマートフォン操作](#phone) · [はじめる](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <strong>日本語</strong> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <a href="../../.github/i18n/README.es.md">Español</a> · <a href="../../.github/i18n/README.fr.md">Français</a> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## ひと言の依頼から動作確認まで

音声やテキストで Bot に依頼すると、対象のプロジェクトを特定し、独立した作業を並行で進めて、結果を次の担当に渡します。

> 注文一覧に CSV 出力を追加。絞り込んだ注文だけを出力し、ダウンロードとコードを確認して。

[![出力を実装 → ダウンロード + 差分レビュー → 絞り込みを修正 → 再テスト](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Claude Code が実装し、Kimi が差分を確認する間に Codex が CSV に余分な注文を発見。Bot が失敗例を Claude Code に戻し、修正後に Codex が一覧と照合します。

**[main でプレビュー · ソースから実行](#getting-started)**

| ワークフロー | dog.codes |
| --- | --- |
| **複数のマシンで連携** | LAN 上の信頼できるパソコンをペアリング。@ でマシン、プロジェクト、担当を指定すると、返答が同じチャットに届きます。SSH プロジェクトは個別に共有できます。 |
| **実際のアプリで確認** | ブラウザ、デスクトップ、モバイルシミュレーターで確認。対応エージェントは失敗をもとに修正して再テストできます。 |
| **進捗を管理** | タスクセンターで並行作業と再実行の理由を確認し、一時停止や再開が可能です。利用枠が尽きたら許可済みの担当に引き継げます。 |

## 対応エージェント

普段使っているエージェントを接続できます。以下の 15 種類との連携は実装済みです。モデル、承認、使用量データ、復旧機能はエージェントとバージョンによって異なります。先に公式ツールでインストールとログインを済ませてください。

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

## 機能

![開発の流れをひとつに](../images/readme/en/overview.png)

<details>
<summary><strong>エージェント間でタスクをシームレスに引き継ぎ</strong></summary>

**同じ会話のまま実行するエージェントをいつでも切り替え、コンテキストは自動で引き継がれます。**

- 作業ごとに最適なエージェントへ。設計は設計が得意なエージェントに、実装の細部は別のエージェントに任せられます。
- あるエージェントのクォータが尽きても、要件を説明し直すことなく別のエージェントが作業を続けます。
- これまでの会話が引き継がれ、引き継いだエージェントは組み込みの履歴ツールで過去のやり取りも参照できます。最初からやり直すのではなく、本当に続きから進みます。

![エージェント間でタスクをシームレスに引き継ぎ](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>クォータと使用量をひと目で把握</strong></summary>

**対応する 15 種類のコーディングエージェントのクォータ、使用量、リセット時刻、バージョンをまとめて管理します。**

- 各エージェントの残りクォータとリセット時刻がひと目でわかり、作業を計画してトークンを無駄なく使えます。
- エージェントのバージョンを一元管理し、ワンクリックでアップグレードできます。
- インストール済みのエージェントとサインイン状態を自動で検出します。
- **同じ Agent で複数のアカウントを使う。** デスクトップアプリの Agent 管理で Codex、Claude Code、Grok Build のアカウントを追加し、会話の Agent 選択メニューで使うアカウントを選びます。サインイン、セッション、利用枠はアカウントごとに分かれます。

![クォータと使用量をひと目で把握](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>エージェント間のコードレビューと修正</strong></summary>

**変更したばかりのコードを別のエージェントにレビューさせ、バグや設計上の欠陥を減らします。セキュリティやパフォーマンスの分析も可能です。**

- 異なるエージェント・異なるモデルが新しい視点で相互にレビューし、ひとつの会話の中に閉じた単一エージェントの死角を避けます。
- 指摘は高・中・低の優先度に分類され、選んだ項目をワンクリックで修正に回せます。
- 修正はレビュー結果と選んだ指摘を添えてメインのエージェントに戻されるため、コンテキストが途切れません。

![エージェント間のコードレビューと修正](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>エージェントをまたいで分岐し、アプローチを比較</strong></summary>

**任意のターンから新しい会話を分岐させ、別のエージェントに違うアイデアを試させられます。元の会話はそのままです。**

- worktree を使えば、アプローチごとのコード変更を互いに分離できます。
- 同じ課題を複数のエージェントにそれぞれ解かせ、良いものを採用できます。

![エージェントをまたいで分岐し、アプローチを比較](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>使い慣れた感覚の Git 管理</strong></summary>

**VS Code に近い Git 操作で、サイドバーからいつもどおりに Diff を管理できます。**

- ステージ、ステージ解除、破棄、無視、Commit、Commit & Push。ツリー表示とリスト表示を切り替えられます。
- 任意のエージェントにワンクリックでコミットメッセージを書かせ、言語も指定できます。

![使い慣れた感覚の Git 管理](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>プロジェクトの実行方法を分析し、ワンクリックで実行</strong></summary>

**プロジェクトの実行・デバッグ方法を分析し、コマンドやスクリプトをクリックで起動できる項目に変換します。**

- プロジェクトごとの起動コマンドを覚えたり、起動のためだけにターミナルを開いたりする必要はもうありません。
- 出力は一か所に集まり、いつでも確認できます。

![プロジェクトの実行方法を分析し、ワンクリックで実行](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>複数フォルダーのプロジェクトに対応</strong></summary>

**フロントエンド、バックエンド、ドキュメントが別々のフォルダー？ ひとつの会話でまとめてエージェントに任せられます。**

- 複数フォルダーにネイティブ対応していないエージェントでも、dog.codes を通せば複数フォルダーのプロジェクトを扱えます。

![複数フォルダーのプロジェクトに対応](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>ターンごとの使用量を明確に</strong></summary>

**ターンごとのトークン使用量、コンテキスト使用率、キャッシュヒット、キャッシュ使用量を確認できます。**

- 現在の会話と各ターンの消費を詳しく把握し、トークンがどこに使われたかがわかります。

![ターンごとの使用量を明確に](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>リモートホストでエージェントを実行・管理</strong></summary>

**コードとエージェントは自分のサーバーに置いたまま。SSH で接続し、同じ dog.codes ワークスペースからリモート開発を進められます。**

- 対応するエージェント CLI をホストにワンクリックでインストール。インストール済みのバージョン、更新、残りクォータ、リセット時刻を GUI で管理できます。
- ホスト上のディレクトリを画面で参照し、フォルダーを選んでプロジェクトを作成。リポジトリをローカルにコピーする必要はありません。
- そのホストで動くエージェントを選んでタスクを依頼。使い慣れた会話 UI でストリーミング応答を確認し、権限の承認や質問への回答ができます。
- リモートのファイル、Git の変更、コードレビュー、ターミナル、プロジェクトの実行コマンドもデスクトップから操作できます。

![リモートホストにエージェントをインストールし、クォータとバージョンを管理](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

ブラウザ、デスクトップ、モバイルシミュレーターで確認。対応エージェントは失敗をもとに修正して再テストできます。

- デスクトップを確認し、アプリを開き、実際の画面でクリック・入力・スクロールできます。
- プロジェクトを実行し、画面上で問題を再現。コードを修正したらアプリに戻り、結果まで検証します。
- グローバルスイッチで一括制御。操作履歴は会話に表示され、Esc で現在のフォアグラウンド操作を中断できます。

対応 CLI とシステム権限が必要です。Mac での操作には macOS 13 以上、ローカルの Pi には 0.99.0 以上が必要です。

</details>

<a id="phone"></a>

## スマートフォンからエージェントを指揮する

**ノート PC は置いて出かけましょう。エージェントはコンピューターで働き続け、指揮権はスマートフォンの手元に。**

スマートフォンを一度ペアリングすれば、以下のすべてをどこからでも実行できます。コードとエージェントはコンピューターの中にとどまります。

![スマートフォンからエージェントを指揮する](../images/readme/en/phone-remote.png)

<details>
<summary><strong>スマホ操作</strong></summary>

- **会話の続き、または新しい会話。** コンピューター上の会話を開いて続けるほか、新しいセッションも開始できます。エージェント、モデル、思考の強さを選び、出力をリアルタイムで確認し、セッションの検索・固定・アーカイブ・フォークも可能です。

  ![会話の続き、または新しい会話](../images/readme/en/switch-agent-phone.png)

- **承認と回答。** 権限リクエストやエージェントの質問がプッシュ通知とともにスマートフォンに届き、ワンタップでエージェントが再開します。承認はすべて、コンピューター上の元の実行と照合されます。

  ![承認と回答](../images/readme/en/permissions.png)

- **レビューとコミット。** 各プロジェクトフォルダーの変更を確認し、ファイルをステージして、エージェントにコミットメッセージを書かせ、コミット、プッシュ、プル、同期。コミット履歴の閲覧やブランチの比較（読み取り専用）もできます。

  ![レビューとコミット](../images/readme/en/git-changes-phone.png)

- **PC のフォルダーからプロジェクトを追加。** コンピューターのフォルダーを閲覧して、プロジェクトとして追加。デスクに戻る必要はありません。

  ![PC のフォルダーからプロジェクトを追加](../images/readme/en/add-project.png)

- **PC のターミナルでコマンドを実行。** 任意のプロジェクトフォルダーでターミナルを開き、コンピューターの本物のシェルで作業できます。

  ![PC のターミナルでコマンドを実行](../images/readme/en/terminal.png)

- **プロジェクトを実行して、スマートフォンで確認。** コンピューターで起動項目を実行し、動作中の Web アプリをスマートフォンでそのまま開きます。

  ![プロジェクトを実行して、スマートフォンで確認](../images/readme/en/run-project-phone.png)

- **必要ならリモートデスクトップ。** コンピューターの画面を表示し、タップ、ドラッグ、スクロール、ピンチ、入力、テキストや画像の貼り付けが可能。画質はネットワークに合わせて自動調整されます。

![必要ならリモートデスクトップ](../images/readme/en/remote-desktop.png)

### 接続の仕組み

- QR コードを一度スキャンするだけで、アカウントは不要です。通信はエンドツーエンドで暗号化されます。複数のコンピューターを登録でき、オンライン状況の確認や、スマートフォンの連携解除はデスクトップ側からいつでも可能です。
- スマートフォンは可能なら直接接続し、できない場合は dog.codes の中継サービスを経由します。中継は暗号化された通信を転送するだけです。
- コンピューターは電源を入れたまま、dog.codes を開いた（または最小化した）状態にしてください。作業やリモートセッション中は、dog.codes が自動スリープを防げます（オフにもできます）。
- リモートデスクトップは macOS と Windows のコンピューターに対応します（Linux の X11 / Wayland は実機テスト待ち）。必要な画面・入力の権限は OS が確認します。

</details>

<a id="getting-started"></a>

## はじめる

[Releases](https://github.com/owlfy-ai/dogcodes/releases) から macOS（Apple シリコン / Intel）または Windows x64 のインストーラーをダウンロードしてください。Linux 版は実機テスト待ちです。Linux で使う場合や自分でビルドする場合は、ソースから実行します。**Rust 1.97.1**、**Node.js 22+**、**pnpm 11** と [Tauri のプラットフォーム依存環境](https://v2.tauri.app/start/prerequisites/)を用意してください。リポジトリをクローンまたはダウンロードし、ルートで実行します。

```bash
pnpm install
pnpm desktop:dev
```

1. 対応エージェントをひとつ以上、公式の手順でインストールしてログインします。
2. dog.codes を開き、利用可能なエージェントを接続してプロジェクトフォルダーを追加します。
3. 会話を作成し、エージェントとモデルを選んで作業内容を伝えます。
4. 実行パネルでコマンドを分析するか、差分を確認してレビューを依頼します。
5. スマートフォンからエージェントを指揮するには、デスクトップアプリで「スマートフォンを接続」を開き、スマートフォンアプリでペアリングコードをスキャンします。

会話、プロジェクト分析、レビュー、コミットメッセージの生成は、選択したエージェントのアカウントと利用枠を使用します。

<details>
<summary>開発に参加する</summary>

```bash
cargo test --workspace
pnpm check
```

`pnpm dev` は模擬データを使うブラウザ版 UI です。実際のエージェントやコマンドを使う場合は `pnpm desktop:dev` を実行してください。

</details>

## 詳しい情報

プルリクエストの前に [CONTRIBUTING.md](../../CONTRIBUTING.md) を読み、セキュリティ問題は [SECURITY.md](../../SECURITY.md) の手順で非公開に報告してください。

### エージェントの接続方式

dog.codes は各エージェントのローカルプロセスのインターフェースに接続します。ACP は Agent Client Protocol の略です。別のネイティブインターフェースを使うエージェントには専用ドライバーを用います。

| エージェント | 接続方式 | 対応するインストール元 |
| --- | --- | --- |
| Codex | ネイティブ `app-server`（JSON-RPC） | デスクトップクライアント + CLI |
| Claude Code | ネイティブ `stream-json` | デスクトップクライアント + CLI |
| Kimi Code | ACP（`kimi acp`） | CLI |
| Grok Build | ACP（`grok agent stdio`） | CLI |
| ZCode | ネイティブ `app-server`（内蔵 `zcode.cjs`） | デスクトップクライアント（内蔵 CLI） |
| Antigravity | ネイティブのヘッドレス `stream-json`（`agy`） | CLI |
| CodeBuddy | ACP（`codebuddy --acp`） | CLI |
| WorkBuddy | ACP（`codebuddy --acp`、専用のサインイン） | CLI（CodeBuddy のもの） |
| Pi | ネイティブ RPC（`pi --mode rpc`） | CLI |
| OpenCode | ACP（`opencode acp`） | デスクトップクライアント + CLI |
| DeepSeek Harness | ACP（`dsh --profile acp`） | デスクトップクライアント + CLI |
| Kiro | ACP（`kiro-cli acp`） | CLI |
| MiniMax Code | ACP（`mcode acp`） | CLI |
| Muse Code | ACP（`muse acp`） | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP（`qodercli --acp` / `qoderclicn --acp`） | デスクトップクライアント + CLI |

「デスクトップクライアント」は、そのクライアントが同梱またはインストールした CLI／ヘッドレス実行環境を再利用することを指し、元の GUI を自動操作する意味ではありません。対応する実行環境の導入が必要で、検出パスと利用可否は OS やバージョンによって異なります。OpenCode のデスクトップ内蔵実行環境の自動検出は、現在 Windows に実装されています。

### 謝辞

Computer use のウィンドウ情報取得、スクリーンショット、マウスとキーボードの操作には、MIT ライセンスの [Cua Driver](https://github.com/trycua/cua) を利用しています。デスクトップ自動化をオープンソースで提供する Cua チームと貢献者の皆さまに感謝します。現在、同梱ドライバーの統合は Windows x64 と macOS に対応しており、Linux は実機テスト待ちです。

エージェントのアイコンにはリポジトリ内の既存素材を使用しています。[出典と表記](../../apps/desktop/src/assets/licenses/README.md)をご確認ください。製品名と商標は各権利者に帰属します。
