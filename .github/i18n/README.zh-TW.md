<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# 一個需求，多個 Agent 協作

用一句話說明目標。dog.codes 讓不同電腦上的程式開發 Agent 自動分工，寫程式、跑測試、互相審查。

[官網](https://dog.codes) · [下載](https://github.com/owlfy-ai/dogcodes/releases/latest) · [觀看示範](https://dog.codes/#workflow) · [功能](#features) · [手機遙控](#phone) · [開始使用](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <strong>繁體中文</strong> · <a href="../../.github/i18n/README.ja.md">日本語</a> · <a href="../../.github/i18n/README.ko.md">한국어</a> · <a href="../../.github/i18n/README.es.md">Español</a> · <a href="../../.github/i18n/README.fr.md">Français</a> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## 從一句需求到驗證通過

用文字或語音告訴 Bot 你的需求。它會辨識專案，讓能同時做的任務平行執行，再把結果交給下一位 Agent。

> 為訂單列表加上 CSV 匯出功能，只匯出篩選後的訂單。實際下載驗證，再審查程式碼。

[![實作匯出 → 下載驗證 + 審查變更 → 修正篩選邏輯 → 重新測試](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Claude Code 實作匯出後，Kimi 審查程式碼，Codex 同時下載驗證。發現 CSV 多了幾筆訂單，Bot 就把失敗案例交回 Claude Code 修正，再由 Codex 對照篩選結果複測。

**[main 分支預覽 · 從原始碼執行](#getting-started)**

| 任務編排 | dog.codes |
| --- | --- |
| **跨電腦協作** | 配對區域網路內的可信電腦，用 @ 指定電腦、專案或 Agent，結果回到目前對話。SSH 專案可逐一分享。 |
| **開啟應用程式驗收** | 在瀏覽器檢查網頁，在桌面操作軟體，或在模擬器驗證手機應用程式。支援工具的 Agent 可以根據結果修正並重測。 |
| **隨時掌握進度** | 在任務中心查看平行進度、暫停或恢復任務，了解重做原因。額度用完時，可由已授權的 Agent 接手。 |

## 支援的 Agent

連接你已經使用的程式開發助手。以下 15 個 Agent 均已整合；可用模型、核准流程、用量資料與恢復能力會依 Agent 及安裝版本而異。請先透過各 Agent 的官方工具完成安裝與登入。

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

## 功能

![把開發流程放在一起](../images/readme/en/overview.png)

<details>
<summary><strong>多 Agent 無縫接續任務</strong></summary>

**同一個對話中可隨時更換執行的 Agent，自動交接上下文。**

- 隨時把工作交給最適合的 Agent：擅長架構的負責設計，擅長細節的負責實作。
- 某個 Agent 額度用盡，換另一個 Agent 接著做，不必重新說明需求。
- 交接時會帶上先前的對話內容，接手的 Agent 也能透過內建歷史工具查閱過往紀錄，是真正接著做，而不是重新開始。

![多 Agent 無縫接續任務](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>隨時掌握額度與用量</strong></summary>

**集中管理 15 種 Coding Agent 的額度、用量、重置時間與版本。**

- 每個 Agent 的剩餘額度和重置時間一目了然，方便安排工作，把每一份 token 都用足。
- 統一管理各 Agent 的版本，一鍵升級。
- 自動發現本機已安裝的 Agent，並偵測登入狀態。
- **同一個 Agent，多個帳號。** 在桌面版的 Agent 管理中為 Codex、Claude Code 或 Grok Build 新增帳號，再從對話的 Agent 選單選擇。各帳號的登入、工作階段和額度彼此獨立。

![隨時掌握額度與用量](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>多 Agent 程式碼審查並修復</strong></summary>

**指定另一個 Agent 審查剛修改的程式碼，減少潛在 bug 與設計缺陷，也可進行安全與效能分析。**

- 不同 Agent、不同模型交叉評審，跳出原本的上下文換個視角，避免單一 Agent 在同一上下文中的盲點。
- 評審結果分為高、中、低優先級，選中問題後一鍵「開始修復」。
- 修復交回主 Agent 執行，並附上審查報告與選中的問題，上下文連貫，改得更準。

![多 Agent 程式碼審查並修復](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>跨 Agent 分叉，平行比較方案</strong></summary>

**從任意一輪分叉出新對話，交給另一個 Agent 嘗試不同思路，原對話不受影響。**

- 配合 worktree，不同方案的程式碼改動彼此隔離。
- 讓不同 Agent 對同一問題各出一版，比較後擇優採用。

![跨 Agent 分叉，平行比較方案](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>符合使用習慣的 Git 管理</strong></summary>

**高度貼近 VS Code 的 Git 操作邏輯，在側邊欄用熟悉的方式管理 Diff。**

- 暫存、取消暫存、捨棄、忽略，Commit 及 Commit & Push，樹狀與清單檢視自由切換。
- 可指定任一 Agent 一鍵產生 Commit Message，並可指定語言。

![符合使用習慣的 Git 管理](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>自動分析專案運行方式，一鍵執行</strong></summary>

**自動分析專案的運行、除錯命令或腳本，轉成可點擊的快速啟動項。**

- 不用再記不同專案各自的啟動命令，也不必專門打開終端機，點一下就能執行。
- 運行輸出集中顯示，隨時查看。

![自動分析專案運行方式，一鍵執行](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>多目錄專案支援</strong></summary>

**前端、後端、文件分散在不同目錄？一個會話全部交給 Agent。**

- 原本不支援多目錄的 Agent，經 dog.codes 管理後也能進行多目錄專案開發。

![多目錄專案支援](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>每一輪的用量明細一目了然</strong></summary>

**每一輪的 token 消耗、上下文佔用、快取命中與快取用量清清楚楚。**

- 詳細掌握目前會話及每一輪對話的消耗，知道 token 花在哪裡。

![每一輪的用量明細一目了然](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>在遠端主機上執行與管理 Agent</strong></summary>

**程式碼與 Agent 留在你自己的伺服器上，透過 SSH 連線，在同一個 dog.codes 工作區中完成遠端開發。**

- 在圖形介面中一鍵安裝支援的 Agent CLI，集中查看已安裝版本、剩餘額度與重設時間，並直接升級。
- 直接瀏覽遠端主機上的目錄，選擇資料夾建立專案，不必將儲存庫複製到本機。
- 選擇在該主機上執行的 Agent 下達任務，沿用熟悉的對話介面查看串流回覆、核准權限請求及回答問題。
- 遠端檔案、Git 變更、程式碼審查、終端機與專案執行命令，都能在桌面端直接操作。

![在遠端主機上一鍵安裝 Agent，管理額度與版本](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

在瀏覽器檢查網頁，在桌面操作軟體，或在模擬器驗證手機應用程式。支援工具的 Agent 可以根據結果修正並重測。

- Agent 能觀察桌面、開啟應用程式，在真實介面中點擊、輸入及捲動。
- 串起開發與驗證：執行專案，在介面中重現問題，修改程式碼後回到軟體驗證結果。
- 透過全域開關統一控制；電腦操作紀錄直接顯示在對話中，按 Esc 可中斷目前的前景操作。

需要相容的 CLI 和系統授權。Mac 上的電腦操作需要 macOS 13 以上，本機 Pi 需要 0.99.0 以上。

</details>

<a id="phone"></a>

## 用手機指揮你的 Agent

**出門不必帶電腦。Agent 在電腦上照常幹活，手機始終掌握指揮權。**

手機只需配對一次，下面的一切都能在任何地方完成。你的程式碼和 Agent 始終留在自己的電腦上。

![用手機指揮你的 Agent](../images/readme/en/phone-remote.png)

<details>
<summary><strong>手機遙控</strong></summary>

- **接續對話或發起新對話。** 接著電腦上的任一對話繼續，也可以新增工作階段：選擇 Agent、模型和思考強度，即時查看串流輸出，還能搜尋、置頂、封存或分岔工作階段。

  ![接續對話或發起新對話](../images/readme/en/switch-agent-phone.png)

- **批准權限，回答提問。** 權限請求和 Agent 的提問會連同推播通知送到手機，點一下 Agent 就繼續工作。每次批准都會與電腦上原本的執行核對。

  ![批准權限，回答提問](../images/readme/en/permissions.png)

- **審查並提交。** 查看每個專案目錄的變更，暫存檔案，讓 Agent 寫好提交說明，再提交、推送、拉取或同步。還能唯讀瀏覽提交歷史、比較分支。

  ![審查並提交](../images/readme/en/git-changes-phone.png)

- **從電腦目錄建立專案。** 瀏覽電腦上的資料夾，選一個加入為專案，不必坐回桌前。

  ![從電腦目錄建立專案](../images/readme/en/add-project.png)

- **在電腦終端機裡執行指令。** 在任一專案目錄開啟終端機，使用你電腦上真實的 Shell。

  ![在電腦終端機裡執行指令](../images/readme/en/terminal.png)

- **執行專案，在手機上看效果。** 在電腦上啟動執行項，手機裡直接開啟正在執行的網頁應用程式。

  ![執行專案，在手機上看效果](../images/readme/en/run-project-phone.png)

- **需要時開啟遠端桌面。** 查看電腦螢幕，點按、拖曳、捲動、捏合縮放、輸入，或貼上文字和圖片，畫質會隨網路狀況自動調整。

![需要時開啟遠端桌面](../images/readme/en/remote-desktop.png)

### 連線方式

- 只需掃一次 QR code，無須帳號。連線全程端對端加密。可配對多台電腦、查看上線狀態，並隨時在桌面端撤銷某支手機。
- 手機能直連時直連，否則回退到 dog.codes 中繼服務，中繼只轉送加密資料。
- 電腦需保持開機，dog.codes 保持開啟或最小化。有任務或遠端工作階段進行時，dog.codes 可以防止電腦自動睡眠，也可以關閉此選項。
- 遠端桌面支援 macOS 和 Windows 電腦（Linux X11 與 Wayland 待實機測試）；系統會要求所需的螢幕與輸入權限。

</details>

<a id="getting-started"></a>

## 開始使用

從 [Releases](https://github.com/owlfy-ai/dogcodes/releases) 下載 macOS（Apple 晶片 / Intel）或 Windows x64 安裝檔。Linux 版待實機測試；在 Linux 上或需要自行建置時，可透過原始碼執行：請先安裝 **Rust 1.97.1**、**Node.js 22+**、**pnpm 11** 及 [Tauri 平台相依套件](https://v2.tauri.app/start/prerequisites/)。複製或下載此儲存庫後，在根目錄執行：

```bash
pnpm install
pnpm desktop:dev
```

1. 依官方方式安裝至少一個支援的 Agent 並登入。
2. 開啟 dog.codes，連接可用 Agent，加入專案目錄。
3. 建立對話，選擇 Agent 和模型，描述要完成的工作。
4. 開啟執行面板分析專案指令，或檢視變更並發起審查。
5. 若要用手機指揮 Agent，請在桌面端開啟「連接手機」，並用手機端掃描配對碼。

Agent 對話、專案分析、審查與提交訊息產生會使用所選 Agent 的帳號，可能消耗其額度。

<details>
<summary>參與開發</summary>

```bash
cargo test --workspace
pnpm check
```

`pnpm dev` 啟動使用模擬資料的瀏覽器介面。使用真實 Agent 與執行專案指令，請執行 `pnpm desktop:dev`。

</details>

## 更多資訊

提交 Pull Request 前請閱讀 [CONTRIBUTING.md](../../CONTRIBUTING.md)；安全問題請依 [SECURITY.md](../../SECURITY.md) 私下回報。

### Agent 接入方式

dog.codes 透過本機程序介面連接各個 Agent。ACP 指 Agent Client Protocol；使用其他原生介面的 Agent 由專用驅動接入。

| Agent | 接入方式 | 支援的安裝來源 |
| --- | --- | --- |
| Codex | 原生 `app-server`（JSON-RPC） | 用戶端 + CLI |
| Claude Code | 原生 `stream-json` | 用戶端 + CLI |
| Kimi Code | ACP（`kimi acp`） | CLI |
| Grok Build | ACP（`grok agent stdio`） | CLI |
| ZCode | 原生 `app-server`（內建 `zcode.cjs`） | 用戶端（內建 CLI） |
| Antigravity | 原生無介面 `stream-json`（`agy`） | CLI |
| CodeBuddy | ACP（`codebuddy --acp`） | CLI |
| WorkBuddy | ACP（`codebuddy --acp`，獨立登入） | CLI（CodeBuddy 的） |
| Pi | 原生 RPC（`pi --mode rpc`） | CLI |
| OpenCode | ACP（`opencode acp`） | 用戶端 + CLI |
| DeepSeek Harness | ACP（`dsh --profile acp`） | 用戶端 + CLI |
| Kiro | ACP（`kiro-cli acp`） | CLI |
| MiniMax Code | ACP（`mcode acp`） | CLI |
| Muse Code | ACP（`muse acp`） | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP（`qodercli --acp` / `qoderclicn --acp`） | 用戶端 + CLI |

「用戶端」指沿用用戶端隨附或安裝的 CLI／無介面執行環境，並非操作原用戶端的圖形介面。用戶端支援以實際安裝對應執行環境為前提，探索路徑與可用性依作業系統及版本而異。OpenCode 用戶端內建執行環境目前已接入 Windows 自動探索。

### 致謝

Computer use 使用 MIT 授權的 [Cua Driver](https://github.com/trycua/cua)，提供視窗讀取、截圖與鍵盤滑鼠互動。感謝 Cua 團隊及貢獻者開源桌面自動化能力。目前隨應用程式整合的驅動支援 Windows x64 和 macOS，Linux 待實機測試。

Agent 圖示沿用儲存庫現有素材，來源與聲明請見[圖示說明](../../apps/desktop/src/assets/licenses/README.md)。產品名稱及商標屬於各自擁有者。
