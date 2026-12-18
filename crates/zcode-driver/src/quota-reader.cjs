// Tool calls are counted: `currentValue` of `usage`, else the reported share.
function toolPercent(limit) {
  const total = limit.usage, used = limit.currentValue ?? (Number.isFinite(limit.remaining) ? total - limit.remaining : null);
  if (Number.isFinite(total) && total > 0 && Number.isFinite(used)) return Math.min(100, Math.max(0, used / total * 100));
  return limit.percentage;
}

/** The plan's tier, such as `pro`, when the monitor names it. */
function planLevel(data) {
  const level = typeof data?.level === 'string' ? data.level.trim() : '';
  return level && level.length <= 24 ? level[0].toUpperCase() + level.slice(1) : null;
}

// Subscription windows reported by the native account monitor.
function windowsFrom(data) {
  if (!Array.isArray(data?.limits)) throw new Error('invalid_payload');
  const windows = [];
  for (const limit of data.limits) {
    let minutes, scope = null;
    if (['TOKENS_LIMIT', 'CREDIT_LIMIT'].includes(limit.type) && limit.unit === 3 && limit.number === 5) minutes = 300;
    else if (['TOKENS_LIMIT', 'CREDIT_LIMIT'].includes(limit.type) && limit.unit === 6 && limit.number === 1) minutes = 10080;
    // The monthly allowance of MCP tool calls (web search, readers). It never stops the
    // model, so it is kept apart from the plan's own windows.
    else if (limit.type === 'TIME_LIMIT' && limit.unit === 5 && limit.number === 1) { minutes = 43200; scope = 'MCP'; }
    else continue;
    const percent = scope ? toolPercent(limit) : limit.percentage;
    if (percent != null && (!Number.isFinite(percent) || percent < 0 || percent > 100)) throw new Error('invalid_payload');
    const reset = limit.nextResetTime;
    if (reset != null && (!Number.isSafeInteger(reset) || reset < 0)) throw new Error('invalid_payload');
    windows.push({ id: `${limit.type}:${limit.unit}:${limit.number}`, scope, windowMinutes: minutes,
      usedPercent: percent ?? null, resetsAtUnix: reset == null ? null : Math.floor(reset / 1000) });
  }
  if (!windows.some(window => !window.scope)) throw new Error('invalid_payload');
  return windows.sort((a, b) => a.windowMinutes - b.windowMinutes);
}

module.exports = { windowsFrom, planLevel };
