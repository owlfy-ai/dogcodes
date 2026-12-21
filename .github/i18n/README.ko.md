<div align="center">

<a href="https://dog.codes/"><img src="../../website/assets/banner.png" alt="dog.codes" width="100%" /></a>

# 하나의 목표. 여러 에이전트.

만들고 싶은 것을 말하세요. dog.codes가 여러 컴퓨터의 코딩 에이전트에게 계획, 구현, 테스트, 리뷰를 나눠 맡깁니다.

[공식 사이트](https://dog.codes) · [다운로드](https://github.com/owlfy-ai/dogcodes/releases/latest) · [데모 보기](https://dog.codes/#workflow) · [기능](#features) · [휴대폰 원격 제어](#phone) · [시작하기](#getting-started)

<a href="../../README.md">English</a> · <a href="../../.github/i18n/README.zh-CN.md">简体中文</a> · <a href="../../.github/i18n/README.zh-TW.md">繁體中文</a> · <a href="../../.github/i18n/README.ja.md">日本語</a> · <strong>한국어</strong> · <a href="../../.github/i18n/README.es.md">Español</a> · <a href="../../.github/i18n/README.fr.md">Français</a> · <a href="../../.github/i18n/README.de.md">Deutsch</a> · <a href="../../.github/i18n/README.pt-BR.md">Português (Brasil)</a>

</div>

## 한 줄 요청부터 검증까지

음성이나 텍스트로 Bot에 요청하세요. 프로젝트를 찾고 독립된 작업을 동시에 진행한 뒤 다음 에이전트에게 결과를 전달합니다.

> 주문 목록에 CSV 내보내기를 추가해 줘. 필터 결과만 내보내고 다운로드와 코드를 확인해 줘.

[![내보내기 구현 → 다운로드 검사 + 변경 검토 → 필터 수정 → 다시 검증](../../.github/images/readme/workflow.png)](https://dog.codes/#workflow)

Claude Code가 구현하고 Kimi가 코드를 리뷰하는 동안 Codex가 CSV에서 불필요한 주문을 발견합니다. Bot은 실패 사례를 Claude Code에 전달하고 Codex가 수정된 파일을 다시 확인합니다.

**[main 미리 보기 · 소스에서 실행](#getting-started)**

| 작업 흐름 | dog.codes |
| --- | --- |
| **컴퓨터 간 협업** | 로컬 네트워크에서 신뢰할 컴퓨터를 연결하고 @로 컴퓨터, 프로젝트 또는 에이전트를 지정하세요. 답변은 같은 대화에 표시됩니다. SSH 프로젝트는 개별 공유합니다. |
| **앱에서 직접 확인** | 브라우저와 데스크톱, 모바일 시뮬레이터에서 확인합니다. 지원 에이전트는 오류를 고치고 다시 테스트할 수 있습니다. |
| **진행 상황 관리** | 작업 센터에서 병렬 작업과 재실행 이유를 확인하고 일시 정지하거나 재개하세요. 한도를 소진하면 승인된 에이전트가 이어받을 수 있습니다. |

## 지원 에이전트

이미 사용 중인 에이전트를 연결하세요. 아래 15개 연동이 구현되어 있습니다. 모델, 승인, 사용량 정보, 복구 기능은 에이전트와 설치 버전에 따라 다릅니다. 먼저 각 에이전트의 공식 도구로 설치하고 로그인하세요.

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

## 기능

![개발 흐름을 한곳에서](../images/readme/en/overview.png)

<details>
<summary><strong>에이전트 간 작업을 끊김 없이 이어받기</strong></summary>

**같은 대화에서 실행할 에이전트를 언제든 바꿀 수 있으며, 컨텍스트는 자동으로 넘겨집니다.**

- 작업마다 가장 잘 맞는 에이전트에게 맡기세요. 설계는 설계에 강한 에이전트가, 세부 구현은 다른 에이전트가 맡습니다.
- 한 에이전트의 할당량이 바닥나도 요구사항을 다시 설명할 필요 없이 다른 에이전트가 이어서 작업합니다.
- 이전 대화가 함께 넘어가고, 이어받은 에이전트는 내장 히스토리 도구로 지난 대화도 찾아볼 수 있습니다. 처음부터 다시 하는 것이 아니라 정말로 이어서 진행합니다.

![에이전트 간 작업을 끊김 없이 이어받기](../images/readme/en/switch-agent.png)

</details>

<details>
<summary><strong>할당량과 사용량을 한눈에</strong></summary>

**지원하는 15가지 코딩 에이전트의 할당량, 사용량, 초기화 시각, 버전을 한곳에서 관리합니다.**

- 에이전트별 남은 할당량과 초기화 시각을 한눈에 보고 작업을 계획해 토큰을 알뜰하게 쓰세요.
- 에이전트 버전을 한곳에서 관리하고 클릭 한 번으로 업그레이드합니다.
- 설치된 에이전트와 로그인 상태를 자동으로 감지합니다.
- **한 에이전트에서 여러 계정 사용.** 데스크톱 앱의 에이전트 관리에서 Codex, Claude Code, Grok Build 계정을 추가한 뒤, 대화의 에이전트 선택 메뉴에서 사용할 계정을 고르세요. 로그인, 세션, 사용 한도는 계정별로 관리됩니다.

![할당량과 사용량을 한눈에](../images/readme/en/usage.png)

</details>

<details>
<summary><strong>에이전트 교차 코드 리뷰와 수정</strong></summary>

**방금 변경한 코드를 다른 에이전트에게 리뷰받아 잠재적인 버그와 설계 결함을 줄이고, 보안·성능 분석도 할 수 있습니다.**

- 서로 다른 에이전트와 모델이 새로운 관점에서 교차 리뷰하여, 한 대화에 갇힌 단일 에이전트의 사각지대를 피합니다.
- 리뷰 결과는 높음·중간·낮음 우선순위로 나뉘며, 원하는 항목을 골라 클릭 한 번으로 수정을 시작합니다.
- 수정은 리뷰 보고서와 선택한 항목을 함께 담아 메인 에이전트에게 돌아가므로 컨텍스트가 끊기지 않습니다.

![에이전트 교차 코드 리뷰와 수정](../images/readme/en/review-fix.png)

</details>

<details>
<summary><strong>에이전트를 넘나드는 분기로 방식 비교</strong></summary>

**원하는 턴에서 새 대화를 분기해 다른 에이전트가 다른 아이디어를 시도하게 할 수 있으며, 원래 대화는 그대로 남습니다.**

- worktree와 함께 쓰면 방식마다의 코드 변경이 서로 격리됩니다.
- 같은 문제를 여러 에이전트에게 각각 맡긴 뒤 가장 좋은 결과를 고르세요.

![에이전트를 넘나드는 분기로 방식 비교](../images/readme/en/fork.png)

</details>

<details>
<summary><strong>익숙한 방식의 Git 관리</strong></summary>

**VS Code와 매우 비슷한 Git 조작 방식으로, 사이드바에서 평소처럼 Diff를 관리합니다.**

- 스테이지, 스테이지 취소, 폐기, 무시, Commit, Commit & Push를 지원하며 트리·목록 보기를 전환할 수 있습니다.
- 원하는 에이전트에게 클릭 한 번으로 커밋 메시지를 작성하게 하고 언어도 지정할 수 있습니다.

![익숙한 방식의 Git 관리](../images/readme/en/git-changes.png)

</details>

<details>
<summary><strong>프로젝트 실행 방법을 분석하고 클릭 한 번으로 실행</strong></summary>

**프로젝트의 실행·디버그 방법을 분석해 명령과 스크립트를 클릭으로 실행할 수 있는 항목으로 바꿔 줍니다.**

- 프로젝트마다 다른 시작 명령을 외우거나, 실행하려고 터미널을 따로 열 필요가 없습니다. 클릭 한 번이면 됩니다.
- 실행 출력은 한곳에 모여 언제든 확인할 수 있습니다.

![프로젝트 실행 방법을 분석하고 클릭 한 번으로 실행](../images/readme/en/run-project.png)

</details>

<details>
<summary><strong>다중 폴더 프로젝트 지원</strong></summary>

**프런트엔드, 백엔드, 문서가 서로 다른 폴더에 있나요? 하나의 대화에서 모두 에이전트에게 맡기세요.**

- 다중 폴더를 기본 지원하지 않는 에이전트도 dog.codes를 통하면 다중 폴더 프로젝트를 개발할 수 있습니다.

![다중 폴더 프로젝트 지원](../images/readme/en/multi-folder.png)

</details>

<details>
<summary><strong>턴별 사용량을 한눈에</strong></summary>

**턴마다 토큰 사용량, 컨텍스트 점유, 캐시 적중과 캐시 사용량을 확인할 수 있습니다.**

- 현재 대화와 각 턴의 소비를 자세히 파악하고, 토큰이 어디에 쓰였는지 알 수 있습니다.

![턴별 사용량을 한눈에](../images/readme/en/turn-usage.png)

</details>

<details>
<summary><strong>원격 호스트에서 에이전트 실행 및 관리</strong></summary>

**코드와 에이전트를 내 서버에 두고 SSH로 연결해, 같은 dog.codes 작업 공간에서 원격 개발을 진행하세요.**

- 지원되는 에이전트 CLI를 호스트에 클릭 한 번으로 설치하고, GUI에서 설치 버전, 업데이트, 남은 할당량과 초기화 시간을 관리합니다.
- 호스트의 디렉터리를 화면에서 탐색하고 폴더를 선택해 프로젝트를 만듭니다. 저장소를 로컬 컴퓨터로 복사할 필요가 없습니다.
- 해당 호스트에서 실행되는 에이전트를 선택해 작업을 지시하고, 익숙한 대화 UI에서 스트리밍 응답 확인, 권한 요청 승인, 질문 답변을 진행합니다.
- 원격 파일, Git 변경 사항, 코드 리뷰, 터미널, 프로젝트 실행 명령도 데스크톱에서 바로 사용할 수 있습니다.

![원격 호스트에 에이전트를 설치하고 할당량과 버전 관리](../images/readme/en/remote-host-agents.png)

</details>

<details>
<summary><strong>Browser Use · Computer Use · Phone Use</strong></summary>

브라우저와 데스크톱, 모바일 시뮬레이터에서 확인합니다. 지원 에이전트는 오류를 고치고 다시 테스트할 수 있습니다.

- 데스크톱을 살펴보고 앱을 열어 실제 화면에서 클릭, 입력, 스크롤할 수 있습니다.
- 프로젝트 실행부터 화면에서 문제 재현, 코드 수정 후 앱에서 결과 확인까지 개발과 검증을 이어갑니다.
- 전역 스위치로 제어하며, 컴퓨터 조작 기록은 대화에 표시됩니다. Esc를 누르면 현재 포그라운드 작업을 중단할 수 있습니다.

호환 CLI와 시스템 권한이 필요합니다. Mac은 macOS 13 이상, 로컬 Pi는 0.99.0 이상이어야 합니다.

</details>

<a id="phone"></a>

## 휴대폰으로 에이전트 지휘하기

**노트북은 집에 두고 가세요. 에이전트는 컴퓨터에서 계속 일하고, 지휘권은 휴대폰이 쥡니다.**

휴대폰을 한 번만 페어링하면 아래의 모든 것을 어디서든 할 수 있습니다. 코드와 에이전트는 계속 내 컴퓨터에 남아 있습니다.

![휴대폰으로 에이전트 지휘하기](../images/readme/en/phone-remote.png)

<details>
<summary><strong>휴대폰 제어</strong></summary>

- **대화를 이어 가거나 새로 시작.** 컴퓨터의 어떤 대화든 열어 이어 가거나 새 세션을 시작하세요. 에이전트, 모델, 사고 강도를 고르고, 출력이 실시간으로 흐르는 모습을 보며, 세션을 검색·고정·보관·분기할 수 있습니다.

  ![대화를 이어 가거나 새로 시작](../images/readme/en/switch-agent-phone.png)

- **승인하고 답하기.** 권한 요청과 에이전트의 질문이 푸시 알림과 함께 휴대폰으로 도착하고, 한 번 탭하면 에이전트가 계속 진행합니다. 모든 승인은 컴퓨터의 원래 실행과 대조해 확인됩니다.

  ![승인하고 답하기](../images/readme/en/permissions.png)

- **검토하고 커밋.** 모든 프로젝트 폴더의 변경 사항을 보고, 파일을 스테이징하고, 에이전트에게 커밋 메시지를 쓰게 한 뒤 커밋·푸시·풀·동기화하세요. 커밋 기록을 열람하고 브랜치를 읽기 전용으로 비교할 수도 있습니다.

  ![검토하고 커밋](../images/readme/en/git-changes-phone.png)

- **PC 폴더로 프로젝트 추가.** 컴퓨터의 폴더를 둘러보고 하나를 프로젝트로 추가하세요. 책상에 다시 앉을 필요가 없습니다.

  ![PC 폴더로 프로젝트 추가](../images/readme/en/add-project.png)

- **PC 터미널에서 명령 실행.** 어떤 프로젝트 폴더에서든 터미널을 열고 컴퓨터의 진짜 셸에서 작업하세요.

  ![PC 터미널에서 명령 실행](../images/readme/en/terminal.png)

- **프로젝트를 실행하고 휴대폰으로 확인.** 컴퓨터에서 실행 항목을 시작하고, 실행 중인 웹 앱을 휴대폰에서 바로 여세요.

  ![프로젝트를 실행하고 휴대폰으로 확인](../images/readme/en/run-project-phone.png)

- **필요할 땐 원격 데스크톱.** 컴퓨터 화면을 보면서 탭, 드래그, 스크롤, 핀치, 입력, 텍스트·이미지 붙여넣기를 할 수 있으며, 화질은 네트워크 상태에 맞춰 조정됩니다.

![필요할 땐 원격 데스크톱](../images/readme/en/remote-desktop.png)

### 연결 방식

- QR 코드를 한 번 스캔하면 되며 계정은 필요 없습니다. 연결은 종단 간 암호화됩니다. 컴퓨터를 여러 대 페어링하고, 접속 상태를 확인하고, 데스크톱 앱에서 언제든 휴대폰 연결을 해제할 수 있습니다.
- 휴대폰은 가능하면 직접 연결하고, 그렇지 않으면 암호화된 트래픽만 전달하는 dog.codes 중계 서비스를 거칩니다.
- 컴퓨터는 켜 둔 채 dog.codes를 열어 두거나 최소화해 두세요. 작업이나 원격 세션이 진행 중일 때는 dog.codes가 컴퓨터의 자동 절전을 막을 수 있으며, 이 옵션은 끌 수 있습니다.
- 원격 데스크톱은 macOS, Windows 컴퓨터를 지원하며(Linux X11 및 Wayland는 실기기 테스트 예정), 필요한 화면·입력 권한은 운영 체제가 요청합니다.

</details>

<a id="getting-started"></a>

## 시작하기

[Releases](https://github.com/owlfy-ai/dogcodes/releases)에서 macOS(Apple 실리콘 / Intel) 또는 Windows x64 설치 파일을 내려받으세요. Linux 버전은 실기기 테스트를 앞두고 있습니다. Linux에서 쓰거나 직접 빌드하려면 소스에서 실행합니다. **Rust 1.97.1**, **Node.js 22+**, **pnpm 11** 및 [Tauri 플랫폼 필수 구성 요소](https://v2.tauri.app/start/prerequisites/)를 설치하세요. 저장소를 복제하거나 내려받은 뒤 루트에서 실행합니다.

```bash
pnpm install
pnpm desktop:dev
```

1. 지원 에이전트를 하나 이상 공식 절차로 설치하고 로그인합니다.
2. dog.codes을 열어 사용 가능한 에이전트를 연결하고 프로젝트 폴더를 추가합니다.
3. 새 대화에서 에이전트와 모델을 고르고 작업을 설명합니다.
4. 실행 패널에서 프로젝트 명령을 분석하거나 변경 사항을 확인하고 리뷰를 요청합니다.
5. 휴대폰으로 에이전트를 지휘하려면 데스크톱 앱에서 **휴대폰 연결**을 열고 휴대폰 앱으로 페어링 코드를 스캔하세요.

대화, 프로젝트 분석, 리뷰, 커밋 메시지 생성은 선택한 에이전트의 계정을 사용하며 할당량을 소비할 수 있습니다.

<details>
<summary>개발 참여</summary>

```bash
cargo test --workspace
pnpm check
```

`pnpm dev`는 모의 데이터를 쓰는 브라우저 UI를 엽니다. 실제 에이전트와 프로젝트 명령에는 `pnpm desktop:dev`를 사용하세요.

</details>

## 자세히 알아보기

Pull Request 전에 [CONTRIBUTING.md](../../CONTRIBUTING.md)를 읽고, 보안 문제는 [SECURITY.md](../../SECURITY.md)에 따라 비공개로 제보해 주세요.

### 에이전트 연결 방식

dog.codes는 각 에이전트의 로컬 프로세스 인터페이스에 연결합니다. ACP는 Agent Client Protocol의 약자이며, 다른 네이티브 인터페이스를 사용하는 에이전트는 전용 드라이버로 연결합니다.

| 에이전트 | 연결 방식 | 지원 설치 유형 |
| --- | --- | --- |
| Codex | 네이티브 `app-server`(JSON-RPC) | 데스크톱 클라이언트 + CLI |
| Claude Code | 네이티브 `stream-json` | 데스크톱 클라이언트 + CLI |
| Kimi Code | ACP(`kimi acp`) | CLI |
| Grok Build | ACP(`grok agent stdio`) | CLI |
| ZCode | 네이티브 `app-server`(내장 `zcode.cjs`) | 데스크톱 클라이언트(내장 CLI) |
| Antigravity | 네이티브 헤드리스 `stream-json`(`agy`) | CLI |
| CodeBuddy | ACP(`codebuddy --acp`) | CLI |
| WorkBuddy | ACP (`codebuddy --acp`, 별도 로그인) | CLI (CodeBuddy CLI) |
| Pi | 네이티브 RPC(`pi --mode rpc`) | CLI |
| OpenCode | ACP(`opencode acp`) | 데스크톱 클라이언트 + CLI |
| DeepSeek Harness | ACP(`dsh --profile acp`) | 데스크톱 클라이언트 + CLI |
| Kiro | ACP(`kiro-cli acp`) | CLI |
| MiniMax Code | ACP(`mcode acp`) | CLI |
| Muse Code | ACP(`muse acp`) | CLI |
| Qoder / [Qoder CN](https://qoder.com.cn/) | ACP(`qodercli --acp` / `qoderclicn --acp`) | 데스크톱 클라이언트 + CLI |

‘데스크톱 클라이언트’는 해당 클라이언트가 포함하거나 설치한 CLI 또는 헤드리스 런타임을 재사용한다는 뜻으로, 원래 GUI를 자동 조작하는 방식이 아닙니다. 해당 런타임이 설치되어 있어야 하며, 검색 경로와 사용 가능 여부는 운영체제와 버전에 따라 달라집니다. OpenCode 데스크톱 내장 런타임의 자동 검색은 현재 Windows에 구현되어 있습니다.

### 감사의 말

Computer use의 창 정보 읽기, 스크린샷, 키보드와 마우스 상호작용에는 MIT 라이선스의 [Cua Driver](https://github.com/trycua/cua)를 사용합니다. 데스크톱 자동화 기능을 오픈소스로 제공한 Cua 팀과 기여자 여러분께 감사드립니다. 현재 번들 드라이버 통합은 Windows x64와 macOS를 지원하며, Linux는 실기기 테스트를 앞두고 있습니다.

에이전트 아이콘은 저장소의 기존 자료를 사용합니다. [출처 및 고지](../../apps/desktop/src/assets/licenses/README.md)를 확인하세요. 제품 이름과 상표는 각 소유자에게 속합니다.
