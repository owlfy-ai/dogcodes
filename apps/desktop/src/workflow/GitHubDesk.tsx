import { SelectField } from "../ChoiceControls";
import { ConfirmDialog } from "../AppDialog";
import { useEffect, useRef, useState } from "react";
import type { CoreClient } from "@dogcodes/protocol";
import { TabBar } from "../TabBar";
import { LoadingStatus } from "../LoadingStatus";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { useI18n } from "../i18n";
import { botRequest } from "./BotNavigation";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { ReviewPatch } from "./CandidateReview";
import { SidebarNavIcon } from "../SidebarNavIcon";
import "../remoteDevices.css";
import "../pageKit.css";
import "./GitHubDesk.css";

type Repo = { projectId: string; repository: string; name: string };
type Connection = { login: string | null; projects: Repo[] };
type Row = {
  number: number;
  title: string;
  author: string;
  assigned: string[];
  reviewers: string[];
  labels: string[];
};
type Page = { items: Row[]; more: boolean };
type Comment = { author?: { login: string; __typename?: string }; body: string };
type Job = {
  workflowId?: string;
  pending?: boolean;
  retry?: boolean;
  state?: string;
  candidate?: string;
  version?: number;
  publication?: { pullRequest?: number };
};
type QueueRow = {
  id: string;
  projectId: string;
  repository: string;
  number: number;
  goal: string;
  ready: boolean;
  state: string;
  publication?: { pullRequest?: number };
};
type Item = {
  canMerge?: boolean;
  headRefName?: string;
  baseRefOid?: string;
  job?: Job;
  watch?: { head?: string; active: boolean; state?: string; round?: number };
  number: number;
  title: string;
  state: string;
  url: string;
  updatedAt: string;
  body: string;
  comments: { nodes: Comment[] };
  ci?: string;
  reviewDecision?: string;
  headRefOid?: string;
  baseRefName?: string;
  isDraft?: boolean;
  unresolved?: number;
  files?: { totalCount: number; nodes: { path: string; additions: number; deletions: number }[] };
  reviewThreads?: {
    nodes: { path: string; isOutdated: boolean; isResolved: boolean; comments: { nodes: Comment[] } }[];
  };
  closingIssuesReferences?: { nodes: { number: number; state: string; title: string }[] };
};
type Selection = Repo & { number: number; pulls: boolean };
type Bot = { id: string | null; name: string };
type Props = {
  client: CoreClient;
  project?: string;
  openBot: (id: string | null, workflow?: string) => void;
};

export function GitHubDesk({ client, project, openBot }: Props) {
  const zh = useI18n().resolvedLanguage.startsWith("zh");
  function state(value?: string) {
    if (!value || !zh) return value;
    const names: Record<string, string> = {
      active: "执行中",
      paused: "已暂停",
      needs_attention: "待处理",
      needsAttention: "待处理",
      cancelling: "停止中",
      cancelled: "已停止",
      completed: "已完成",
      pending: "等待检查",
      feedback: "收到反馈",
      handled: "已交给 Bot",
      limit: "已达返工上限",
      green: "检查通过",
      changed: "版本或授权已变化",
      closed: "已关闭",
      stopped: "已停止",
      attention: "需要处理",
      OPEN: "进行中",
      CLOSED: "已关闭",
      MERGED: "已合并",
      CHANGES_REQUESTED: "需要修改",
      APPROVED: "已批准",
      REVIEW_REQUIRED: "等待审查",
      SUCCESS: "通过",
      FAILURE: "失败",
      ERROR: "出错",
      EXPECTED: "等待运行",
      PENDING: "进行中",
    };
    return names[value] ?? value;
  }
  const [connection, connect] = useState<Connection>();
  const [repoId, setRepo] = useState(project);
  const [tab, change] = useState("issues");
  const [closed, setClosed] = useState(false);
  const [page, go] = useState(1);
  const [list, show] = useState<(Selection & Row)[]>([]);
  const [more, next] = useState(false);
  const [selected, select] = useState<Selection>();
  const [detail, view] = useState<Item>();
  const [patch, setPatch] = useState<string>();
  const [busy, wait] = useState(false);
  const [loading, load] = useState(true);
  const [error, fail] = useState("");
  const [revision, refresh] = useState(0);
  const [bots, setBots] = useState<Bot[]>([]);
  const [bot, setBot] = useState<string | null>(null);
  const [queue, setQueue] = useState<QueueRow[]>([]);
  const [confirm, setConfirm] = useState<"merge" | "watch" | "update_pr" | "handoff">();
  const trigger = useRef<HTMLElement | null>(null);
  const repo = connection?.projects.find((p) => p.projectId === repoId);
  const todo = tab === "todo";
  const spinner = useLoadingVisibility(loading);
  const detailsLoading = useLoadingVisibility(Boolean(selected && !detail && !error));
  const unavailable = zh
    ? "未能读取 GitHub，请检查账号和仓库权限。"
    : "GitHub unavailable. Check your account and repository access.";
  function request<T>(request: object) {
    return botRequest(client, bot)<T>({ type: "github", request });
  }
  function reset() {
    select(undefined);
    view(undefined);
    setPatch(undefined);
    show([]);
    next(false);
    fail("");
  }
  useEffect(() => {
    let live = true;
    load(true);
    fail("");
    Promise.all([
      botRequest(client)<Connection>({ type: "github", request: { action: "connect" } }),
      botRequest(client)<Bot[]>({ type: "bots" }),
    ])
      .then(([data, b]) => {
        if (!live) return;
        connect(data);
        setBots(b);
        setBot((current) => (b.some((x) => x.id === current) ? current : (b[0]?.id ?? null)));
        setRepo((old) => old ?? data.projects[0]?.projectId);
      })
      .catch(() => {
        if (live) fail(unavailable);
      })
      .finally(() => {
        if (live) load(false);
      });
    return () => {
      live = false;
    };
  }, [client, revision]);
  useEffect(() => {
    if (!connection?.login || (!repo && !todo)) return;
    let live = true;
    load(true);
    fail("");
    const repos = todo ? connection.projects : repo ? [repo] : [];
    const login = connection.login;
    Promise.allSettled(
      repos.flatMap(({ projectId, repository, name }) =>
        (todo ? [false, true] : [tab === "pulls"]).map(async (pulls) => {
          const result = await botRequest(client)<Page>({
            type: "github",
            request: { action: "list", projectId, repository, closed: !todo && closed, pulls, page },
          });
          return {
            more: result.more,
            items: result.items
              .filter(
                (i) =>
                  !todo ||
                  i.assigned.includes(login) ||
                  i.reviewers.includes(login) ||
                  (pulls && i.author === login),
              )
              .map((i) => ({ ...i, projectId, repository, name, pulls })),
          };
        }),
      ),
    ).then((results) => {
      if (!live) return;
      const pages = results.flatMap((r) => (r.status === "fulfilled" ? [r.value] : []));
      if (pages.length !== results.length) fail(unavailable);
      show(pages.flatMap((p) => p.items));
      next(pages.some((p) => p.more));
      load(false);
    });
    return () => {
      live = false;
    };
  }, [connection, repo, tab, page, closed, client, todo]);
  useEffect(() => {
    view(undefined);
    setPatch(undefined);
    if (!selected) return;
    let live = true;
    const { projectId, repository, number } = selected;
    request<Item>({ action: "item", projectId, repository, number })
      .then((v) => {
        if (live) view(v);
      })
      .catch(() => {
        if (live) fail(unavailable);
      });
    return () => {
      live = false;
    };
  }, [selected, bot, client]);

  // Never change a revision underneath a confirmation or a diff being read.
  useEffect(() => {
    if (!selected || !detail?.watch?.active || busy || confirm || patch !== undefined) return;
    let live = true;
    const timer = window.setTimeout(async () => {
      const { projectId, repository, number } = selected;
      try {
        const current = await request<Item>({ action: "item", projectId, repository, number });
        if (live) view(current);
      } catch {
        if (live) fail(unavailable);
      }
    }, 90000);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [detail, selected, bot, client, busy, confirm, patch]);
  useEffect(() => {
    if (!todo) return;
    let live = true;
    setQueue([]);
    request<QueueRow[]>({ action: "queue" })
      .then((q) => {
        if (live) setQueue(q);
      })
      .catch(() => {
        if (live) fail(unavailable);
      });
    return () => {
      live = false;
    };
  }, [todo, client, bot, revision]);
  const target = selected && {
    projectId: selected.projectId,
    repository: selected.repository,
    number: selected.number,
  };
  async function action(run: () => Promise<void>) {
    if (busy) return;
    wait(true);
    fail("");
    try {
      await run();
    } catch {
      fail(zh ? "操作未确认，请刷新后核对最新状态。" : "Action not confirmed. Refresh to check status.");
    } finally {
      wait(false);
    }
  }
  const labels = {
    handoff: zh ? "交给 Bot" : "Send to Bot",
    watch: zh ? "监听并自动修复" : "Watch and repair",
    merge: zh ? "合并 PR" : "Merge PR",
    update_pr: zh ? "推送修复" : "Push fix",
  };
  function ask(button: HTMLElement, kind: NonNullable<typeof confirm>) {
    trigger.current = button;
    setConfirm(kind);
  }
  async function commit() {
    if (!selected || !detail || !confirm) return;
    const job = detail.job;
    const result = await request<Job>({
      ...target,
      action: confirm,
      head: detail.headRefOid,
      ...(confirm === "handoff"
        ? { updatedAt: detail.updatedAt }
        : confirm === "merge"
          ? { base: detail.baseRefOid }
          : confirm === "update_pr"
            ? {
                branch: detail.headRefName,
                id: job?.workflowId,
                version: job?.version,
                candidate: job?.candidate,
              }
            : { enabled: true }),
    });
    setConfirm(undefined);
    if (confirm === "handoff") openBot(bot, result.workflowId);
    else {
      view(undefined);
      select({ ...selected });
    }
  }
  const chooseBot = bots.length > 0 && (
    <SelectField
      compact
      aria-label="Bot"
      disabled={busy}
      value={bot ?? ""}
      onChange={(value) => {
        view(undefined);
        setPatch(undefined);
        setBot(value || null);
      }}
    >
      {bots.map((b) => (
        <option key={b.id ?? ""} value={b.id ?? ""}>
          {b.name}
        </option>
      ))}
    </SelectField>
  );
  return (
    <section className="workspace remote-page gh-desk" aria-label="GitHub">
      <div className="remote-page-content">
        <div className="page-intro">
          <p>
            {zh
              ? "查看项目的 Issue 和 PR，交给 Bot 处理并跟进结果。"
              : "Browse issues and pull requests, delegate to a Bot and follow delivery."}
          </p>
          <div className="page-intro-actions">
            {connection?.login && <span className="page-row-meta">@{connection.login}</span>}
            <button
              className="page-button"
              disabled={busy || loading}
              onClick={() => {
                reset();
                connect(undefined);
                refresh((v) => v + 1);
              }}
            >
              <svg
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.7"
                strokeLinecap="round"
                strokeLinejoin="round"
                aria-hidden="true"
              >
                <path d="M3 4v6h6M21 20v-6h-6M3 10a9 9 0 0 1 15-4l2 2M21 14a9 9 0 0 1-15 4l-2-2" />
              </svg>
              {zh ? "刷新" : "Refresh"}
            </button>
          </div>
        </div>
        <div className="page-section-header">
          {" "}
          <TabBar
            label="GitHub"
            items={[
              { id: "issues", label: "Issues" },
              { id: "pulls", label: "Pull Requests" },
              { id: "todo", label: zh ? "我的待办" : "My work" },
            ]}
            selected={tab}
            onSelect={(id) => {
              if (!busy) {
                reset();
                go(1);
                change(id);
                setClosed(false);
              }
            }}
          />
          <div className="page-section-actions">
            {!todo && connection?.projects.length ? (
              <>
                <SelectField
                  compact
                  disabled={busy || todo}
                  aria-label={zh ? "仓库" : "Repository"}
                  value={repoId ?? ""}
                  onChange={(id) => {
                    reset();
                    setRepo(id);
                    go(1);
                  }}
                >
                  {!repo && <option value={repoId ?? ""}>{zh ? "选择仓库" : "Select repository"}</option>}
                  {connection?.projects.map((p) => (
                    <option key={p.projectId} value={p.projectId}>
                      {p.repository} · {p.name}
                    </option>
                  ))}
                </SelectField>
              </>
            ) : null}
            {chooseBot}
          </div>
        </div>
        {error && !confirm && (
          <p role="alert" className="page-alert">
            {error}
          </p>
        )}
        {!connection?.login && connection ? (
          <div className="page-empty">
            <span className="page-empty-icon">
              <SidebarNavIcon kind="github" />
            </span>
            <strong>{zh ? "连接 GitHub 账号" : "Connect GitHub"}</strong>
            <p>
              {zh
                ? "在终端运行 gh auth login 登录后，点击刷新。"
                : "Run gh auth login in Terminal, then refresh."}
            </p>
          </div>
        ) : connection && !repo && !todo ? (
          <div className="page-empty">
            <span className="page-empty-icon">
              <SidebarNavIcon kind="github" />
            </span>
            <strong>{zh ? "未关联 GitHub 仓库" : "No linked repository"}</strong>
            <p>
              {zh
                ? "添加一个 GitHub 项目，或选择已配置 GitHub origin 的本地项目。"
                : "Add a GitHub project or select one with a GitHub origin."}
            </p>
          </div>
        ) : (
          <div className="gh-grid" data-detail={!!selected}>
            <aside>
              {todo && page === 1 && queue.length > 0 && (
                <div className="page-section">
                  <div className="page-section-header">
                    <h2>{zh ? "Bot 任务" : "Bot tasks"}</h2>
                    <span className="page-count">{queue.length}</span>
                  </div>
                  <div className="page-list">
                    {queue.map((j) => (
                      <button
                        className="page-row"
                        key={j.id}
                        disabled={busy}
                        onClick={() => openBot(bot, j.id)}
                      >
                        <span className="page-row-main">
                          <span className="page-row-title">{j.goal}</span>
                          <span className="page-row-meta">
                            {j.repository} #{j.number} ·{" "}
                            {j.ready ? (zh ? "待确认交付" : "Review delivery") : state(j.state)}
                          </span>
                        </span>
                      </button>
                    ))}
                  </div>
                </div>
              )}
              <div className="page-section">
                <div className="page-section-header">
                  <h2>
                    {todo
                      ? zh
                        ? "需要关注"
                        : "For you"
                      : closed
                        ? zh
                          ? "已关闭"
                          : "Closed"
                        : zh
                          ? "进行中"
                          : "Open"}
                  </h2>
                  {!loading && list.length > 0 && (
                    <span className="page-count">
                      {list.length}
                      {more ? "+" : ""}
                    </span>
                  )}
                  {!todo && (
                    <button
                      className="page-button page-section-actions"
                      data-tone="ghost"
                      disabled={busy}
                      onClick={() => {
                        reset();
                        go(1);
                        setClosed(!closed);
                      }}
                    >
                      {closed ? (zh ? "查看进行中" : "Show open") : zh ? "查看已关闭" : "Show closed"}
                    </button>
                  )}
                </div>
                {spinner.pending ? (
                  spinner.visible && <LoadingStatus layout="panel">GitHub</LoadingStatus>
                ) : list.length === 0 && !error ? (
                  <div className="page-empty">
                    <span className="page-empty-icon">
                      <SidebarNavIcon kind="github" />
                    </span>
                    <strong>
                      {todo
                        ? zh
                          ? "暂无待办"
                          : "Nothing to review"
                        : more
                          ? zh
                            ? "本页暂无事项"
                            : "Nothing on this page"
                          : zh
                            ? "暂无匹配项"
                            : "No matching items"}
                    </strong>
                    {todo && (
                      <p>
                        {zh
                          ? "这里显示分配给你的事项、你发起的 PR 和审查请求。"
                          : "Assigned issues, authored pull requests and review requests appear here."}
                      </p>
                    )}
                  </div>
                ) : (
                  list.length > 0 && (
                    <div className="page-list">
                      {list.map((r) => (
                        <button
                          key={r.projectId + "-" + r.number}
                          className="page-row"
                          disabled={busy}
                          aria-current={selected?.projectId === r.projectId && selected?.number === r.number}
                          onClick={() => {
                            fail("");
                            view(undefined);
                            setPatch(undefined);
                            select({ ...r });
                          }}
                        >
                          <span className="gh-kind" data-closed={closed}>
                            {r.pulls ? (
                              <SidebarNavIcon kind="github" />
                            ) : (
                              <svg
                                aria-hidden="true"
                                viewBox="0 0 20 20"
                                fill="none"
                                stroke="currentColor"
                                strokeWidth="1.6"
                              >
                                <circle cx="10" cy="10" r="7.5" />
                                {closed ? (
                                  <path d="m6 10 3 3 5-6" />
                                ) : (
                                  <circle cx="10" cy="10" r="1.2" fill="currentColor" />
                                )}
                              </svg>
                            )}
                          </span>
                          <span className="page-row-main">
                            <span className="page-row-title">{r.title}</span>
                            <span className="page-row-meta">
                              {todo ? r.repository + " · " : ""}
                              {r.pulls ? "PR" : "Issue"} #{r.number} · {r.author}
                              {r.labels.slice(0, 2).map((l) => (
                                <span className="page-badge" key={l}>
                                  {l}
                                </span>
                              ))}
                            </span>
                          </span>
                          <svg
                            className="gh-chevron"
                            viewBox="0 0 20 20"
                            fill="none"
                            stroke="currentColor"
                            strokeWidth="1.6"
                            aria-hidden="true"
                          >
                            <path d="m8 5 5 5-5 5" />
                          </svg>
                        </button>
                      ))}
                    </div>
                  )
                )}
                {(page > 1 || more) && (
                  <footer>
                    {page > 1 && (
                      <button
                        className="page-button"
                        disabled={busy}
                        onClick={() => {
                          reset();
                          go(page - 1);
                        }}
                      >
                        {zh ? "上一页" : "Previous"}
                      </button>
                    )}
                    {more && (
                      <button
                        className="page-button"
                        disabled={busy}
                        onClick={() => {
                          reset();
                          go(page + 1);
                        }}
                      >
                        {zh ? "下一页" : "Next"}
                      </button>
                    )}
                  </footer>
                )}
              </div>
            </aside>
            {selected && (
              <article key={selected.projectId + selected.number} className="page-list">
                <div className="gh-detail-heading">
                  <span className="page-row-meta">
                    {selected.repository} #{selected.number}
                  </span>
                  <button
                    className="page-button"
                    data-tone="ghost"
                    disabled={busy}
                    onClick={() => {
                      select(undefined);
                      fail("");
                    }}
                  >
                    {zh ? "返回列表" : "Back to list"}
                  </button>
                </div>
                {!detail ? (
                  detailsLoading.visible && <LoadingStatus layout="panel">GitHub</LoadingStatus>
                ) : (
                  <>
                    <span className="page-badge" data-tone={detail.state === "OPEN" ? "ok" : undefined}>
                      {state(detail.state)}
                      {detail.isDraft ? (zh ? " · 草稿" : " · Draft") : ""}
                    </span>
                    <h2>{detail.title}</h2>
                    {detail.headRefOid && (
                      <div className="page-row-meta gh-review-meta">
                        <span>CI {state(detail.ci) ?? (zh ? "暂无结果" : "No results")}</span>
                        {detail.reviewDecision && <span>{state(detail.reviewDecision)}</span>}
                        {!!detail.unresolved && (
                          <span>
                            {zh ? `${detail.unresolved} 条讨论待处理` : `Unresolved threads · ${detail.unresolved}`}
                          </span>
                        )}
                        <span>
                          {detail.headRefOid.slice(0, 10)} → {detail.baseRefName}
                        </span>
                      </div>
                    )}
                    <footer>
                      {detail.job && !detail.job.retry ? (
                        <button
                          className="page-button"
                          disabled={busy}
                          onClick={() => openBot(bot, detail.job?.workflowId)}
                        >
                          {zh ? "查看 Bot 任务" : "Open Bot task"} {state(detail.job.state)}
                        </button>
                      ) : (
                        detail.state === "OPEN" && (
                          <button
                            className="send"
                            disabled={busy}
                            onClick={(e) => ask(e.currentTarget, "handoff")}
                          >
                            {labels.handoff}
                          </button>
                        )
                      )}
                      {detail.headRefOid && detail.state === "OPEN" && (
                        <>
                          {detail.watch?.active ? (
                            <button
                              className="page-button"
                              disabled={busy}
                              onClick={() =>
                                void action(async () => {
                                  await request({
                                    ...target,
                                    action: "watch",
                                    head: detail.watch?.head ?? detail.headRefOid,
                                    enabled: false,
                                  });
                                  select({ ...selected });
                                })
                              }
                            >
                              {zh ? "停止监听" : "Stop watching"}
                            </button>
                          ) : (
                            <button
                              className="page-button"
                              disabled={busy}
                              onClick={(e) => ask(e.currentTarget, "watch")}
                            >
                              {labels.watch}
                            </button>
                          )}
                          {detail.job?.candidate && (
                            <button
                              className="page-button"
                              disabled={busy}
                              onClick={(e) => ask(e.currentTarget, "update_pr")}
                            >
                              {labels.update_pr}
                            </button>
                          )}
                          {detail.canMerge && (
                            <button
                              className="page-button"
                              disabled={busy}
                              onClick={(e) => ask(e.currentTarget, "merge")}
                            >
                              {labels.merge}
                            </button>
                          )}
                        </>
                      )}
                      {detail.headRefOid && (
                        <button
                          className="page-button"
                          disabled={busy}
                          onClick={() =>
                            void action(async () =>
                              setPatch(
                                patch === undefined
                                  ? await request<string>({
                                      ...target,
                                      action: "patch",
                                      head: detail.headRefOid,
                                    })
                                  : undefined,
                              ),
                            )
                          }
                        >
                          {patch !== undefined ? (zh ? "收起" : "Hide") : zh ? "查看改动" : "View diff"}
                        </button>
                      )}
                    </footer>
                    {detail.watch?.state && (
                      <small>
                        {zh ? "监听" : "Watch"} · {state(detail.watch.state)} · {zh ? "返工" : "Repairs"}{" "}
                        {detail.watch.round}/3
                      </small>
                    )}
                    {detail.job?.publication?.pullRequest && <p>PR #{detail.job.publication.pullRequest}</p>}
                    {patch !== undefined && <ReviewPatch diff={patch} />}
                    <div className="gh-description">
                      <Markdown
                        skipHtml
                        remarkPlugins={[remarkGfm]}
                        disallowedElements={["img", "a", "input"]}
                        unwrapDisallowed
                      >
                        {detail.body}
                      </Markdown>
                    </div>
                    {detail.files && (
                      <details>
                        <summary>
                          {zh ? "改动文件" : "Changed files"} · {detail.files.totalCount}
                        </summary>
                        {detail.files.nodes.map((f) => (
                          <p key={f.path}>
                            {f.path}　+{f.additions} −{f.deletions}
                          </p>
                        ))}
                      </details>
                    )}
                    {detail.closingIssuesReferences?.nodes.map((i) => (
                      <p key={i.number}>
                        #{i.number} {i.title} · {state(i.state)}
                      </p>
                    ))}
                    {detail.reviewThreads?.nodes
                      .filter((t) => !t.isResolved && !t.isOutdated)
                      .map((t, i) => (
                        <blockquote key={i}>
                          <strong>{t.path}</strong>
                          <p>{t.comments.nodes[0]?.body}</p>
                        </blockquote>
                      ))}
                    {detail.comments.nodes.map((c, i) =>
                      c.author?.__typename === "Bot" ? (
                        <details key={i} className="gh-automation">
                          <summary>
                            {c.author.login} · {zh ? "自动更新" : "Automated update"}
                          </summary>
                          <p>{c.body.replace(/\s+/g, " ").trim()}</p>
                        </details>
                      ) : (
                        <blockquote key={i}>
                          <strong>{c.author?.login}</strong>
                          <p>{c.body}</p>
                        </blockquote>
                      ),
                    )}
                  </>
                )}
              </article>
            )}
          </div>
        )}
      </div>
      {confirm && selected && detail && (
        <ConfirmDialog
          title={labels[confirm]}
          confirmLabel={labels[confirm]}
          busy={busy}
          returnFocus={trigger}
          onCancel={() => setConfirm(undefined)}
          onConfirm={() => void action(commit)}
        >
          <p>
            {selected.repository} #{detail.number} · {detail.title}
          </p>
          {confirm === "merge" ? (
            <p>
              {detail.headRefOid} → {detail.baseRefName} · {detail.baseRefOid}
            </p>
          ) : confirm === "update_pr" ? (
            <p>
              {detail.job?.candidate} → {detail.headRefName}
            </p>
          ) : (
            <>
              <p>
                {bots.find((b) => b.id === bot)?.name} · {selected.name}
              </p>
              <p>
                {confirm === "watch"
                  ? zh
                    ? "每 90 秒检查此提交的 CI 和审查意见，最多自动返工 3 次。提交变化后停止。"
                    : "Check CI and reviews every 90 seconds. Up to three repairs, until the commit changes."
                  : zh
                    ? "将需求和近期讨论交给 Bot，按其执行权限开发和测试。"
                    : "Share the task and recent discussion with this Bot for implementation and testing under its permissions."}
              </p>
              {detail.headRefOid && (
                <p>
                  {zh ? "请先在本地项目检出此提交" : "Check out this commit locally first"} ·{" "}
                  {detail.headRefOid}
                </p>
              )}
              <p>{zh ? "推送与合并需另行确认。" : "Push and merge require separate confirmation."}</p>
            </>
          )}
          {error && <p role="alert">{error}</p>}
        </ConfirmDialog>
      )}
    </section>
  );
}
