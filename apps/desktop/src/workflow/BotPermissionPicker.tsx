import { useEffect, useState } from "react";
import { PermissionMenu } from "../PermissionMenu";
import { useI18n } from "../i18n";
import { botCopy } from "../i18n/bot";
import type { Settings } from "./BotSettings";

type Profile = Settings["profile"];

/** What the tasks this Bot plans may do. Saved with the Bot, so it stays until changed. */
export function BotPermissionPicker({ profile, disabled, choose }: {
  profile: Profile;
  disabled: boolean;
  choose: (profile: Profile) => void;
}) {
  const { resolvedLanguage, t } = useI18n();
  const c = botCopy(resolvedLanguage);
  const [open, setOpen] = useState(false);
  useEffect(() => { if (disabled) setOpen(false); }, [disabled]);
  const modes = [
    { id: "auto", label: c.autonomous, description: c.autoHint, dangerous: false },
    { id: "fullAccess", label: c.fullAccess, description: c.fullWarning, dangerous: true },
  ];
  // Limits from older versions hold until the user picks a permission.
  const legacy = profile.autonomy === "suggest" || profile.autonomy === "collaborate";
  const selected = legacy ? null : profile.fullAccess ? "fullAccess" : "auto";
  const mode = modes.find(m => m.id === selected);
  const label = mode?.label ?? c.previous;
  const summary = t("permissionPicker.currentTooltip", { label });
  return <PermissionMenu providerId="bot" title={c.executionPermission} label={label} summary={summary}
    tooltip={summary + "\n" + (mode?.description ?? c.legacyAccess)} mode={mode} modes={modes} selected={selected}
    open={open} setOpen={setOpen} disabled={disabled} hint={legacy ? c.legacyAccess : c.permissionScope}
    onSelect={id => {
      if (id !== selected) choose({ ...profile, fullAccess: id === "fullAccess", autonomy: "develop" });
    }} />;
}
