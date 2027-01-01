import { PageButton } from "../PageButton";
import { SelectField } from "../ChoiceControls";
import { ConfirmDialog } from "../AppDialog";
import { useEffect, useRef, useState } from "react";
import type { CoreClient } from "@dogcodes/protocol";
import { TabBar } from "../TabBar";
import { LoadingStatus } from "../LoadingStatus";
import { useLoadingVisibility } from "../useLoadingVisibility";
import { githubDeskCopy } from "../i18n/githubDesk";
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
  const copy = githubDeskCopy(useI18n().resolvedLanguage);
  function state(value?: string) {
    const names: Record<string, string> = copy.status;
    return value && Object.hasOwn(names, value) ? names[value] : value;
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
  const [error, fail] = useState<"" | "unavailable" | "unconfirmed">("");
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
        if (live) fail("unavailable");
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
      if (pages.length !== results.length) fail("unavailable");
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
        if (live) fail("unavailable");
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
        if (live) fail("unavailable");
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
        if (live) fail("unavailable");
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
      fail("unconfirmed");
    } finally {
      wait(false);
    }
  }
  const labels = {
    handoff: copy.handoff,
    watch: copy.watch,
    merge: copy.merge,
    update_pr: copy.update_pr,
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
          <p>{copy.intro}</p>
          <div className="page-intro-actions">
            {connection?.login && <span className="page-row-meta">@{connection.login}</span>}
            <PageButton icon="refresh"
              disabled={busy || loading}
              onClick={() => {
                reset();
                connect(undefined);
                refresh((v) => v + 1);
              }}
            >
              {copy.refresh}
            </PageButton>
          </div>
        </div>
        <div className="page-section-header">
          {" "}
          <TabBar
            label="GitHub"
            items={[
              { id: "issues", label: copy.issues },
              { id: "pulls", label: copy.pulls },
              { id: "todo", label: copy.myWork },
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
                  aria-label={copy.repository}
                  value={repoId ?? ""}
                  onChange={(id) => {
                    reset();
                    setRepo(id);
                    go(1);
                  }}
                >
                  {!repo && <option value={repoId ?? ""}>{copy.chooseRepository}</option>}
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
            {copy[error]}
          </p>
        )}
        {!connection?.login && connection ? (
          <div className="page-empty">
            <span className="page-empty-icon">
              <SidebarNavIcon kind="github" />
            </span>
            <strong>{copy.connect}</strong>
            <p>{copy.loginHint}</p>
          </div>
        ) : connection && !repo && !todo ? (
          <div className="page-empty">
            <span className="page-empty-icon">
              <SidebarNavIcon kind="github" />
            </span>
            <strong>{copy.noRepository}</strong>
            <p>{copy.repositoryHint}</p>
          </div>
        ) : (
          <div className="gh-grid" data-detail={!!selected}>
            <aside>
              {todo && page === 1 && queue.length > 0 && (
                <div className="page-section">
                  <div className="page-section-header">
                    <h2>{copy.botTasks}</h2>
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
                            {j.ready ? copy.reviewDelivery : state(j.state)}
                          </span>
                        </span>
                      </button>
                    ))}
                  </div>
                </div>
              )}
              <div className="page-section">
                <div className="page-section-header">
                  <h2>{todo ? copy.forYou : closed ? copy.closed : copy.open}</h2>
                  {!loading && list.length > 0 && (
                    <span className="page-count">
                      {list.length}
                      {more ? "+" : ""}
                    </span>
                  )}
                  {!todo && (
                    <PageButton
                      className="page-section-actions"
                      tone="ghost"
                      disabled={busy}
                      onClick={() => {
                        reset();
                        go(1);
                        setClosed(!closed);
                      }}
                    >
                      {closed ? copy.showOpen : copy.showClosed}
                    </PageButton>
                  )}
                </div>
                {spinner.pending ? (
                  spinner.visible && <LoadingStatus layout="panel">GitHub</LoadingStatus>
                ) : list.length === 0 && !error ? (
                  <div className="page-empty">
                    <span className="page-empty-icon">
                      <SidebarNavIcon kind="github" />
                    </span>
                    <strong>{todo ? copy.emptyTodo : more ? copy.emptyPage : copy.noMatches}</strong>
                    {todo && <p>{copy.todoHint}</p>}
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
                      <PageButton icon="back"
                        disabled={busy}
                        onClick={() => {
                          reset();
                          go(page - 1);
                        }}
                      >
                        {copy.previous}
                      </PageButton>
                    )}
                    {more && (
                      <PageButton icon="next"
                        disabled={busy}
                        onClick={() => {
                          reset();
                          go(page + 1);
                        }}
                      >
                        {copy.next}
                      </PageButton>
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
                  <PageButton icon="back"
                    tone="ghost"
                    disabled={busy}
                    onClick={() => {
                      select(undefined);
                      fail("");
                    }}
                  >
                    {copy.back}
                  </PageButton>
                </div>
                {!detail ? (
                  detailsLoading.visible && <LoadingStatus layout="panel">GitHub</LoadingStatus>
                ) : (
                  <>
                    <span className="page-badge" data-tone={detail.state === "OPEN" ? "ok" : undefined}>
                      {state(detail.state)}
                      {detail.isDraft ? copy.draft : ""}
                    </span>
                    <h2>{detail.title}</h2>
                    {detail.headRefOid && (
                      <div className="page-row-meta gh-review-meta">
                        <span>CI {state(detail.ci) ?? copy.noResults}</span>
                        {detail.reviewDecision && <span>{state(detail.reviewDecision)}</span>}
                        {!!detail.unresolved && (
                          <span>
                            {copy.unresolved(detail.unresolved)}
                          </span>
                        )}
                        <span>
                          {detail.headRefOid.slice(0, 10)} → {detail.baseRefName}
                        </span>
                      </div>
                    )}
                    <footer>
                      {detail.job && !detail.job.retry ? (
                        <PageButton
                          disabled={busy}
                          onClick={() => openBot(bot, detail.job?.workflowId)}
                        >
                          {copy.openBotTask} {state(detail.job.state)}
                        </PageButton>
                      ) : (
                        detail.state === "OPEN" && (
                          <PageButton
                            tone="primary"
                            disabled={busy}
                            onClick={(e) => ask(e.currentTarget, "handoff")}
                          >
                            {labels.handoff}
                          </PageButton>
                        )
                      )}
                      {detail.headRefOid && detail.state === "OPEN" && (
                        <>
                          {detail.watch?.active ? (
                            <PageButton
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
                              {copy.stopWatching}
                            </PageButton>
                          ) : (
                            <PageButton
                              disabled={busy}
                              onClick={(e) => ask(e.currentTarget, "watch")}
                            >
                              {labels.watch}
                            </PageButton>
                          )}
                          {detail.job?.candidate && (
                            <PageButton
                              disabled={busy}
                              onClick={(e) => ask(e.currentTarget, "update_pr")}
                            >
                              {labels.update_pr}
                            </PageButton>
                          )}
                          {detail.canMerge && (
                            <PageButton
                              disabled={busy}
                              onClick={(e) => ask(e.currentTarget, "merge")}
                            >
                              {labels.merge}
                            </PageButton>
                          )}
                        </>
                      )}
                      {detail.headRefOid && (
                        <PageButton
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
                          {patch !== undefined ? copy.hide : copy.viewDiff}
                        </PageButton>
                      )}
                    </footer>
                    {detail.watch?.state && (
                      <small>
                        {copy.watching} · {state(detail.watch.state)} · {copy.repairs}{" "}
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
                          {copy.changedFiles} · {detail.files.totalCount}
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
                            {c.author.login} · {copy.automatedUpdate}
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
              <p>{confirm === "watch" ? copy.watchHint : copy.handoffHint}</p>
              {detail.headRefOid && (
                <p>
                  {copy.checkoutFirst} ·{" "}
                  {detail.headRefOid}
                </p>
              )}
              <p>{copy.separateConfirmation}</p>
            </>
          )}
          {error && <p role="alert">{copy[error]}</p>}
        </ConfirmDialog>
      )}
    </section>
  );
}
