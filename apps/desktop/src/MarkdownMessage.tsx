import { LoadingStatus } from "./LoadingStatus";
import { isTauri } from "@tauri-apps/api/core";
import { invoke } from "./projectRuntime";
import { mathSyntax } from "./mathSyntax";
import { StreamingMarkdown } from "./streamingMarkdown";
import { useSmoothText } from "./useSmoothText";
import {
  Children,
  createContext,
  useContext,
  isValidElement,
  memo,
  useMemo,
  useEffect,
  useId,
  useState,
  useRef,
  type ReactNode,
} from "react";
import Markdown, { defaultUrlTransform, type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import katex from "katex";
import rehypeHighlight from "rehype-highlight";
import "katex/dist/katex.min.css";
import "./conversation.css";
import { translate, useI18n } from "./i18n";
import { userFacingError } from "./userFacingError";

function textOf(node: ReactNode): string {
  return Children.toArray(node)
    .map((n) =>
      typeof n === "string" || typeof n === "number"
        ? String(n)
        : isValidElement<{ children?: ReactNode }>(n)
          ? textOf(n.props.children)
          : "",
    )
    .join("");
}
function Copy({ text }: { text: string }) {
  const { t } = useI18n();
  const [status, setStatus] = useState<"" | "incomplete" | "copied" | "failed">("");
  useEffect(() => {
    if (!status) return;
    const timer = setTimeout(() => setStatus(""), 2000);
    return () => clearTimeout(timer);
  }, [status]);
  return (
    <button
      type="button"
      onClick={() => {
        if (!navigator.clipboard) { setStatus("incomplete"); return; }
        void navigator.clipboard.writeText(text).then(
          () => setStatus("copied"),
          () => setStatus("failed"),
        );
      }}
      aria-label={status ? t(`markdown.copy.${status}`) : t("markdown.copySource")}
    >
      {status ? t(`markdown.copy.${status}`) : t("common.copy")}
    </button>
  );
}
function MathExpression({
  source,
  display = false,
}: {
  source: string;
  display?: boolean;
}) {
  const html = useMemo(
    () =>
      katex.renderToString(source, {
        displayMode: display,
        throwOnError: false,
        trust: false,
        strict: "ignore",
        maxExpand: 1000,
      }),
    [source, display],
  );
  return (
    <span
      className={display ? "math-block" : "math-inline"}
      data-tooltip={source}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}
let diagramQueue = Promise.resolve();
function Diagram({ source, pending }: { source: string; pending: boolean }) {
  const { t } = useI18n();
  const id = useId().replace(/[^a-zA-Z0-9]/g, "");
  const container = useRef<HTMLElement>(null);
  const [svg, setSvg] = useState("");
  const [error, setError] = useState("");
  const [code, setCode] = useState(false);
  const [large, setLarge] = useState(false);
  const [zoom, setZoom] = useState(1);
  const currentTheme = () =>
    document.documentElement.dataset.theme ||
    (window.matchMedia?.("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light");
  const [theme, setTheme] = useState(currentTheme);
  useEffect(() => {
    const observer = new MutationObserver(() => setTheme(currentTheme()));
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme", "class", "style"],
    });
    const media = window.matchMedia?.("(prefers-color-scheme: dark)");
    const changed = () => setTheme(currentTheme());
    media?.addEventListener("change", changed);
    return () => {
      observer.disconnect();
      media?.removeEventListener("change", changed);
    };
  }, []);
  useEffect(() => {
    let active = true;
    setSvg("");
    setError("");
    if (pending) return;
    if (source.length > 30000) {
      setError("tooLarge");
      return;
    }
    // Avoid loading and laying out diagrams that only cross the virtual
    // overscan area while the reader is scrolling through a long thread.
    const panel = container.current?.closest("[data-virtual]")?.closest(".timeline, .bot-log");
    let timer: ReturnType<typeof setTimeout>;
    const schedule = () => {
      clearTimeout(timer);
      timer = setTimeout(draw, 160);
    };
    function draw() {
      panel?.removeEventListener("scroll", schedule);
      diagramQueue = diagramQueue
        .catch(() => {})
        .then(async () => {
          if (!active) return;
          try {
            const { default: mermaid } = await import("mermaid");
            if (!active) return;
            mermaid.initialize({
              startOnLoad: false,
              securityLevel: "strict",
              suppressErrorRendering: true,
              maxTextSize: 30000,
              theme: theme === "dark" ? "dark" : "default",
            });
            const result = await mermaid.render(`diagram${id}`, source);
            if (active) setSvg(result.svg);
          } catch {
            if (active) setError("renderFailed");
          }
        });
    }
    if (panel) {
      panel.addEventListener("scroll", schedule);
      schedule();
    } else draw();
    return () => {
      active = false;
      clearTimeout(timer);
      panel?.removeEventListener("scroll", schedule);
    };
  }, [source, pending, id, theme]);
  return (
    <section
      ref={container}
      className={`diagram-block ${large ? "expanded" : ""}`}
      aria-label={t("markdown.diagram")}
    >
      <header>
        <span>Mermaid</span>
        <button type="button" onClick={() => setCode(!code)}>
          {t(code ? "markdown.chart" : "markdown.source")}
        </button>
        <Copy text={source} />
        <button type="button" onClick={() => setLarge(!large)}>
          {t(large ? "markdown.collapse" : "markdown.expand")}
        </button>
        {large && (
          <>
            <button
              type="button"
              aria-label={t("markdown.zoomOut")}
              onClick={() => setZoom((z) => Math.max(0.5, z - 0.25))}
            >
              −
            </button>
            <button
              type="button"
              aria-label={t("markdown.zoomIn")}
              onClick={() => setZoom((z) => Math.min(3, z + 0.25))}
            >
              ＋
            </button>
          </>
        )}
      </header>
      {pending && <LoadingStatus>{t("markdown.generating")}</LoadingStatus>}
      {error && <small role="status">{t(`markdown.error.${error}`)}</small>}
      {code || error || pending ? (
        <pre>
          <code>{source}</code>
        </pre>
      ) : svg ? (
        <div className="diagram-scroll">
          <div
            role="img"
            aria-label={t("markdown.diagramImage")}
            style={{ width: `${zoom * 100}%` }}
            dangerouslySetInnerHTML={{ __html: svg }}
          />
        </div>
      ) : (
        <LoadingStatus>{t("markdown.drawing")}</LoadingStatus>
      )}
    </section>
  );
}
function CodeBlock({
  children,
  pending,
}: {
  children: ReactNode;
  pending: boolean;
}) {
  const { t } = useI18n();
  const child = Children.toArray(children)[0];
  const language = isValidElement<{ className?: string }>(child)
    ? /language-([^\s]+)/.exec(child.props.className ?? "")?.[1]
    : undefined;
  const source = textOf(children).replace(/\n$/, "");
  if (language === "math")
    return pending ? (
      <pre className="pending-math">{source}</pre>
    ) : (
      <MathExpression source={source} display />
    );
  if (language === "mermaid")
    return <Diagram source={source} pending={pending} />;
  return (
    <section className="code-block">
      <header>
        <span>{language || t("markdown.code")}</span>
        <Copy text={source} />
      </header>
      <pre>{children}</pre>
    </section>
  );
}
/** The task whose workspace a local link in this message resolves against. */
const LinkTaskContext = createContext<string | undefined>(undefined);
const scheme = /^[a-z][a-z0-9+.-]*:/i;
/** A link to a local file: an absolute, relative or `file:` path, not a web URL or anchor. */
export function localLinkPath(href: string | undefined): string | null {
  if (!href || href.startsWith("#") || href.startsWith("//") || href.startsWith("~")) return null;
  let path = href;
  if (/^file:/i.test(path)) path = path.replace(/^file:(\/\/(localhost)?)?/i, "");
  else if (scheme.test(path) && !/^[a-z]:[\\/]/i.test(path)) return null;
  path = path.replace(/[?#].*$/, "");
  try { path = decodeURI(path); } catch { /* keep the raw path */ }
  if (/^\/[a-z]:\//i.test(path)) path = path.slice(1);
  return path || null;
}
function WebsiteLink({ href, children }: { href?: string; children: ReactNode }) {
  const { t } = useI18n();
  const taskId = useContext(LinkTaskContext);
  const [error, setError] = useState("");
  const local = localLinkPath(href);
  return <><a href={href} target="_blank" rel="noopener noreferrer" onClick={event => {
    if (local) {
      // Never let the webview navigate to a file path.
      event.preventDefault();
      if (!taskId || !isTauri()) { setError(t("openFile.openFailed")); return; }
      setError("");
      void invoke("core_open_workspace_file", { taskId, path: local })
        .catch(cause => setError(userFacingError(cause, t("openFile.openFailed"))));
      return;
    }
    if (!href || !/^https?:\/\//i.test(href) || !isTauri()) return;
    event.preventDefault();
    setError("");
    void invoke("open_website", { url: href }).catch(() => setError(t("markdown.browserFailed")));
  }}>{children}</a>{error && <small role="alert">{error}</small>}</>;
}
const workspaceRoots = new Map<string, Promise<string[]>>();
function rootsOf(taskId: string): Promise<string[]> {
  let roots = workspaceRoots.get(taskId);
  if (!roots) {
    roots = invoke<string[]>("core_workspace_roots", { taskId });
    roots.catch(() => workspaceRoots.delete(taskId));
    workspaceRoots.set(taskId, roots);
  }
  return roots;
}
/** Every (root, relative path) a local image path may name, most specific first. */
export function imageCandidates(path: string, roots: string[]): { root: number; path: string }[] {
  const normalize = (value: string) => value.replaceAll("\\", "/").replace(/\/+$/, "");
  const target = normalize(path);
  if (/^(\/|[a-z]:\/)/i.test(target)) {
    return roots.map((root, index) => ({ root: index, path: normalize(root) }))
      .filter(root => target.startsWith(`${root.path}/`))
      .sort((a, b) => b.path.length - a.path.length)
      .map(root => ({ root: root.root, path: target.slice(root.path.length + 1) }));
  }
  const relative = target.replace(/^(\.\/)+/, "");
  return relative ? roots.map((_, root) => ({ root, path: relative })) : [];
}
async function loadLocalImage(taskId: string, path: string): Promise<string | null> {
  for (const candidate of imageCandidates(path, await rootsOf(taskId))) {
    try {
      const preview = await invoke<{ image: string | null }>("core_workspace_preview", { taskId, ...candidate });
      if (preview.image) return preview.image;
    } catch { /* try the next root */ }
  }
  return null;
}
/** A webview cannot load a file path, so a workspace image is read on the host as a data URL. */
function MarkdownImage({ src, alt }: { src?: string; alt?: string }) {
  const taskId = useContext(LinkTaskContext);
  const local = localLinkPath(src);
  const [loaded, setLoaded] = useState<{ path: string; url: string | null }>();
  useEffect(() => {
    if (!local || !taskId || !isTauri()) return;
    let active = true;
    void loadLocalImage(taskId, local).catch(() => null)
      .then(url => { if (active) setLoaded({ path: local, url }); });
    return () => { active = false; };
  }, [local, taskId]);
  const label = alt || translate("markdown.image");
  if (!local) return <WebsiteLink href={src}><img src={src} alt={label} loading="lazy" /></WebsiteLink>;
  const url = loaded?.path === local ? loaded.url : undefined;
  return <WebsiteLink href={src}>
    {url ? <img src={url} alt={label} /> : url === null || !taskId || !isTauri() ? label : <span className="markdown-image-loading" aria-label={label} />}
  </WebsiteLink>;
}
/** Keep local paths (react-markdown drops `file:` and `C:\` URLs) for the local handlers above. */
function urlTransform(url: string): string {
  return localLinkPath(url) ? url : defaultUrlTransform(url);
}
const SourceContext = createContext({ text: "", streaming: false });
const messageComponents: Components = {
  code: ({ children, className }) =>
    className?.includes("math-inline") ? (
      <MathExpression source={textOf(children)} />
    ) : (
      <code className={className}>{children}</code>
    ),
  pre: function MarkdownPre({ children, node }) {
    const { text, streaming } = useContext(SourceContext);
    const end = node?.position?.end.offset ?? 0;
    const source = text.slice(node?.position?.start.offset ?? 0, end);
    const closed = source.trimStart().startsWith("$$")
      ? /\n\s*\$\$\s*$/.test(source)
      : /\n\s*(`{3,}|~{3,})\s*$/.test(source);
    const pending = streaming && end >= text.trimEnd().length && !closed;
    return <CodeBlock pending={pending}>{children}</CodeBlock>;
  },
  table: ({ children }) => (
    <div className="markdown-table">
      <table>{children}</table>
    </div>
  ),
  a: ({ children, href }) => (
    <WebsiteLink href={href}>{children}</WebsiteLink>
  ),
  img: ({ src, alt }) => <MarkdownImage src={typeof src === "string" ? src : undefined} alt={alt} />,
};
const remarkPlugins = [remarkGfm, remarkMath];
const highlightedPlugins: NonNullable<Parameters<typeof Markdown>[0]["rehypePlugins"]> = [
  [rehypeHighlight, { detect: false, ignoreMissing: true }],
];
const noPlugins: typeof highlightedPlugins = [];
const MarkdownBlock = memo(function MarkdownBlock({ text, pending }: { text: string; pending: boolean }) {
  const source = useMemo(() => ({ text, streaming: pending }), [text, pending]);
  // Do not repeatedly tokenize a growing code block. Closed, stable blocks
  // retain their own provider and memoized Markdown tree while the tail grows.
  const openFence = pending && /^ {0,3}(`{3,}|~{3,})[^\n]*\n/.test(text)
    && !/\n {0,3}(`{3,}|~{3,})\s*$/.test(text.trimEnd());
  return <SourceContext.Provider value={source}>
    <Markdown skipHtml remarkPlugins={remarkPlugins} urlTransform={urlTransform}
      rehypePlugins={openFence ? noPlugins : highlightedPlugins} components={messageComponents}>
      {text}
    </Markdown>
  </SourceContext.Provider>;
});

export const MarkdownMessage = memo(function MarkdownMessage({
  text,
  streaming = false,
  taskId,
}: {
  text: string;
  streaming?: boolean;
  /** Lets local file links open from this task's workspace. */
  taskId?: string;
}) {
  const normalized = useMemo(() => mathSyntax(text), [text]);
  const segmenter = useRef(new StreamingMarkdown());
  const blocks = useMemo(() => segmenter.current.update(normalized, streaming), [normalized, streaming]);
  return (
    <LinkTaskContext.Provider value={taskId}>
      <div className="markdown-body">
        {blocks.map(block => <MarkdownBlock key={block.offset} text={block.text} pending={block.pending} />)}
      </div>
    </LinkTaskContext.Provider>
  );
});

export const StreamingMarkdownMessage = memo(function StreamingMarkdownMessage({
  text, streaming = false, taskId,
}: { text: string; streaming?: boolean; taskId?: string }) {
  const visible = useSmoothText(text, streaming);
  return <MarkdownMessage text={visible} streaming={streaming} taskId={taskId} />;
});
