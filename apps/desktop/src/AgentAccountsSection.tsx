import { useEffect, useRef, useState } from "react";
import { ulid } from "ulid";
import type { AgentAccount, AgentAccountView, CoreClient, QuotaSnapshotView } from "@dogcodes/protocol";
import { t, type ResolvedLanguage } from "./i18n";
import { AppDialog, ConfirmDialog, DialogButton } from "./AppDialog";
import { LoadingStatus } from "./LoadingStatus";
import { QuotaWindows, quotaDiagnostic } from "./QuotaPanel";
import { localizedAgentError } from "./agentI18n";
import { accountName, loadAgentAccounts, newAccountId, publishAgentAccounts, supportsAccounts, useAgentAccounts } from "./agentAccounts";
import "./agentAccounts.css";

const saved = ({ accountId, providerId, label }: AgentAccount): AgentAccount => label ? { accountId, providerId, label } : { accountId, providerId };

/**
 * Extra sign-ins of one agent on this computer. Each signs in through the agent's own
 * CLI in a terminal, then runs as its own executor with its own sessions and quota.
 */
export function AgentAccountsSection({ client, providerId, installationId, views, lang }: {
  client: CoreClient; providerId: string; installationId: string; views: QuotaSnapshotView[]; lang: ResolvedLanguage;
}) {
  const all = useAgentAccounts(client);
  const accounts = all.accounts.filter(account => account.providerId === providerId);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Accounts whose sign-in terminal was opened; they are checked again when the window returns.
  const [awaiting, setAwaiting] = useState<ReadonlySet<string>>(new Set());
  const [renaming, setRenaming] = useState<{ account: AgentAccountView; label: string } | null>(null);
  const [removing, setRemoving] = useState<AgentAccountView | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const checking = useRef(false);

  const check = async (replace: boolean) => {
    if (!client.refreshAgentAccounts || checking.current) return;
    checking.current = true;
    try {
      const view = await client.refreshAgentAccounts(providerId, replace);
      publishAgentAccounts(view);
      setAwaiting(previous => new Set([...previous].filter(id => !view.accounts.some(account => account.accountId === id && account.ready))));
    } catch (cause) {
      setError(localizedAgentError(cause, "agentUi.loginFailed", lang));
    } finally {
      checking.current = false;
    }
  };

  useEffect(() => {
    if (!awaiting.size) return;
    // A fresh login replaces the one an account already runs with.
    const replace = accounts.some(account => awaiting.has(account.accountId) && account.ready);
    const onFocus = () => void check(replace);
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  });

  if (!supportsAccounts(providerId) || !client.setAgentAccounts || !client.openAgentLogin || !client.refreshAgentAccounts) return null;

  const run = async (key: string, action: () => Promise<void>) => {
    if (busy) return;
    setBusy(key); setError(null);
    try { await action(); } finally { setBusy(null); }
  };
  const save = async (next: AgentAccount[]) => {
    try {
      await client.setAgentAccounts!({ accounts: next.map(saved) }, all.revision, `cmd_${ulid()}`);
    } catch (cause) {
      // Another window may have changed the list first; show what is saved now.
      void loadAgentAccounts(client);
      setError(t("agentUi.accountSaveFailed", undefined, lang));
      throw cause;
    }
    publishAgentAccounts(await client.refreshAgentAccounts!(providerId, false));
  };
  const login = async (accountId: string) => {
    try {
      await client.openAgentLogin!(installationId, accountId);
      setAwaiting(previous => new Set(previous).add(accountId));
    } catch (cause) {
      setError(localizedAgentError(cause, "agentUi.loginFailed", lang));
    }
  };
  const add = () => run("add", async () => {
    const accountId = newAccountId();
    try { await save([...all.accounts, { accountId, providerId }]); } catch { return; }
    await login(accountId);
  });
  const rename = (account: AgentAccountView, label: string) => run(account.accountId, async () => {
    try {
      await save(all.accounts.map(item => item.accountId === account.accountId ? { ...item, label: label.trim() || null } : item));
      setRenaming(null);
    } catch { /* The message is shown in the section. */ }
  });
  const remove = (account: AgentAccountView) => run(account.accountId, async () => {
    try {
      await save(all.accounts.filter(item => item.accountId !== account.accountId));
      setAwaiting(previous => { const next = new Set(previous); next.delete(account.accountId); return next; });
    } catch { /* The message is shown in the section. */ }
    setRemoving(null);
  });
  const nameOf = (account: AgentAccountView) => accountName(account) ?? t("agentUi.unnamedAccount", undefined, lang);

  return <div className="agent-accounts">
    <div className="agent-accounts-heading">
      <h4>{t("agentUi.accounts", undefined, lang)}</h4>
      <button ref={addButton} type="button" className="agent-account-action" disabled={!!busy} aria-busy={busy === "add"} onClick={() => void add()}>
        {busy === "add" ? <LoadingStatus>{t("agentUi.addAccount", undefined, lang)}</LoadingStatus> : t("agentUi.addAccount", undefined, lang)}
      </button>
    </div>
    {!accounts.length && <p className="agent-accounts-hint">{t("agentUi.accountsHint", undefined, lang)}</p>}
    {!!accounts.length && <ul className="agent-account-list">
      {accounts.map(account => {
        const quota = views.find(view => view.installationId === installationId && view.accountId === account.accountId);
        const state = account.ready ? "ready" : account.signedIn ? "starting" : "signed-out";
        const details = [account.label?.trim() ? account.email : null, account.organization, account.plan].filter(Boolean).join(" · ");
        const pending = awaiting.has(account.accountId);
        return <li className="agent-account" key={account.accountId} aria-busy={busy === account.accountId}>
          <div className="agent-account-row">
            <div className="agent-account-identity">
              <strong>{nameOf(account)}</strong>
              {details && <span>{details}</span>}
            </div>
            <span className="agent-account-status" data-state={state}>
              {t(state === "ready" ? "agentUi.accountReady" : state === "starting" ? "agentUi.accountStarting" : "agentUi.accountSignedOut", undefined, lang)}
            </span>
            <div className="agent-account-actions">
              {pending
                ? <button type="button" className="agent-account-action" disabled={!!busy} onClick={() => void run(account.accountId, () => check(account.ready))}>{t("agentUi.accountCheck", undefined, lang)}</button>
                : <button type="button" className="agent-account-action" disabled={!!busy} onClick={() => void run(account.accountId, () => login(account.accountId))}>
                  {t(account.signedIn ? "agentUi.accountRelogin" : "agentUi.accountLogin", undefined, lang)}
                </button>}
              <button type="button" className="agent-account-action" disabled={!!busy} onClick={() => setRenaming({ account, label: account.label ?? "" })}>{t("agentUi.accountRename", undefined, lang)}</button>
              <button type="button" className="agent-account-action" data-tone="danger" disabled={!!busy} onClick={() => setRemoving(account)}>{t("agentUi.accountRemove", undefined, lang)}</button>
            </div>
          </div>
          {pending && <p className="agent-accounts-hint" role="status">{t("agentUi.accountLoginHint", undefined, lang)}</p>}
          {account.ready && quota?.quota?.windows.length ? <QuotaWindows quota={quota.quota} lang={lang} />
            : account.ready && quota?.diagnostic ? <p className="agent-quota-notice">{quotaDiagnostic(quota.diagnostic, lang)}</p> : null}
        </li>;
      })}
    </ul>}
    {error && <p className="agent-accounts-error" role="alert">{error}</p>}
    {renaming && <AppDialog title={t("agentUi.accountRenameTitle", undefined, lang)} onCancel={() => setRenaming(null)}
      onSubmit={() => void rename(renaming.account, renaming.label)} actions={<>
        <DialogButton icon="cancel" onClick={() => setRenaming(null)}>{t("common.cancel", undefined, lang)}</DialogButton>
        <DialogButton type="submit" tone="primary" icon="check" disabled={!!busy}>{t("agentUi.accountRename", undefined, lang)}</DialogButton>
      </>}>
      <input className="agent-account-label-input" data-dialog-default="" maxLength={64} value={renaming.label}
        placeholder={t("agentUi.accountRenamePlaceholder", undefined, lang)} aria-label={t("agentUi.accountRenameTitle", undefined, lang)}
        onChange={event => setRenaming({ ...renaming, label: event.target.value })} />
    </AppDialog>}
    {removing && <ConfirmDialog title={t("agentUi.accountRemoveTitle", { name: nameOf(removing) }, lang)} tone="danger" icon="trash"
      confirmLabel={t("agentUi.accountRemove", undefined, lang)} busy={busy === removing.accountId} returnFocus={addButton}
      onConfirm={() => void remove(removing)} onCancel={() => setRemoving(null)}>
      <p>{t("agentUi.accountRemoveBody", undefined, lang)}</p>
    </ConfirmDialog>}
  </div>;
}
