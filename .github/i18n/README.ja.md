<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# 目標は一つ。チームで開発。

作りたいものを伝えるだけ。dog.codes が複数のパソコンのエージェントに計画、実装、テスト、レビューを割り振ります。

[公式サイト](https://dog.codes) · [ダウンロード](https://github.com/owlfy-ai/dogcodes/releases/latest) · [デモを見る](https://dog.codes/#workflow) · [機能](#features) · [はじめる](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <strong>日本語</strong> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <a href="../../.github/i18n/README.es.md">Español</a> · <a href="../../.github/i18n/README.fr.md">Français</a> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## やりたいことを伝えると、エージェントが連携

得意分野の異なるエージェントが並行して調査・開発し、互いにレビュー。ブラウザ、PC、スマホを使って動作を確かめます。

> 講座サイトで見た続きを PC やスマホで再生できるようにして。スマホが再接続しても古い進捗で上書きしないで。テスト後に私が確認してからプッシュしてサイトを公開して。

[![並行調査 → 方針決定 → 並行開発 → 相互レビュー → 実機テスト → 修正と再確認 → 公開](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Antigravity が Web、Claude Code が PC のプレーヤー、OpenCode がスマホの同期を担当。相互レビュー後、スマホの再接続で 12:30 から 08:00 に戻る問題を検出。OpenCode が修正して全端末で再確認し、あなたの承認とマージを経て既存の仕組みでサイトが公開されます。

| エージェントをまたいで開発 | dog.codes |
| --- | --- |
| **利用枠が尽きても引き継ぐ** | 残量とリセット時刻を確認し、会話履歴ごと次の担当に渡せます。 |
| **2つの実装を並行で試す** | 会話を分岐し、独立した Git ワークツリーで実装。差分を比べて選べます。 |
| **アプリを起動して検証** | 対応エージェントがブラウザ、デスクトップ、モバイルシミュレーターで確認し、不具合を修正して再テストします。 |
| **マシンを使い分ける** | @ でペアリング済みのパソコンを指定するか、SSH で接続。リモートビルドの結果をチャットで確認できます。 |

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

<a id="getting-started"></a>

## はじめる

[Releases](https://github.com/owlfy-ai/dogcodes/releases) から macOS（Apple シリコン / Intel）または Windows x64 のインストーラーをダウンロードしてください。Linux 版は実機テスト待ちです。Linux で使う場合や自分でビルドする場合は、ソースから実行します。**Rust 1.97.1**、**Node.js 22+**、**pnpm 11** と [Tauri のプラットフォーム依存環境](https://v2.tauri.app/start/prerequisites/)を用意してください。リポジトリをクローンまたはダウンロードし、ルートで実行します。

```bash
pnpm install
npm run dev
```

1. 対応エージェントをひとつ以上、公式の手順でインストールしてログインします。
2. dog.codes を開き、利用可能なエージェントを接続してプロジェクトフォルダーを追加します。
3. 会話を作成し、エージェントとモデルを選んで作業内容を伝えます。
4. 実行パネルでコマンドを分析するか、差分を確認してレビューを依頼します。

会話、プロジェクト分析、レビュー、コミットメッセージの生成は、選択したエージェントのアカウントと利用枠を使用します。

<details>
<summary>開発に参加する</summary>

```bash
cargo test --workspace
pnpm check
```

`npm run dev` と `pnpm dev` はデスクトップの開発アプリを起動します。ブラウザ版 UI だけを見る場合は `npm run dev:web` を使います。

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
