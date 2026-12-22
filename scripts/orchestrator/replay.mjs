// Local only. This intentionally excludes live providers, devices and publication.
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

process.chdir(fileURLToPath(new URL('../..', import.meta.url)));
function run(program, ...args) {
  const result = spawnSync(program, args, {
    encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
    env: { ...process.env, RUST_MIN_STACK: process.env.RUST_MIN_STACK || '16777216' },
  });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    console.error(result.stderr.slice(-2500), result.stdout.slice(-3500));
    throw new Error(program + ' failed');
  }
  return result.stdout;
}
run(process.execPath, 'scripts/check-release-inputs.mjs');
run(process.execPath, '--test', 'scripts/orchestrator/quality.test.mjs');
run(process.execPath, '--test', ...['prepare-git', 'package-desktop', 'desktop-release', 'updater-signing'].map(name => 'scripts/' + name + '.test.mjs'));
const tests = run('cargo','test','--locked','-p','agent-core','-p','agent-store','--lib','--',
  'workflow','startup_tests::','--nocapture','--test-threads=4');
const required = [
  'reopening_does_not_repair_or_backfill_existing_schema',
  'newer_format_is_refused_without_modifying_the_file',
  'workflow_stop_requires_manual_retry_and_restores_work_and_context',
  'coordinator_quota_handoff_waits_for_first_reset_and_fences_stale_callbacks',
  'workflow_recovers_lost_submit_receipt_and_early_terminal_without_replaying',
  'points_delivery_requires_real_green_tests_and_current_review',
  'points_workflow_snapshot_preserves_drafts_and_applies_only_agent_changes',
  'workflow_shadow_points_delivery_preserves_user_files',
  'passing_claims_empty_tests_stale_reviews_and_exhaustion_never_notify_ready',
  'quota_reassignment_retains_attempt_identity_across_replay',
  'coordinator_cannot_restart_a_manually_stopped_worker',
  'points_group_waits_for_verified_import_and_replays',
  'points_review_reopens_only_owner_and_downstream_then_verifies_again',
  'bot_chat_boundaries_survive_resume_and_reject_invalid_threads',
  'assistant_text_cannot_submit_plans_or_approve_delivery',
  'workflow_corrects_desktop_plan_after_inspection_without_dispatching',
  'bot_answers_from_project_sources_and_never_executes_text',
  'auto_testing_prefers_an_independent_available_provider',
  'workflow_paired_monitor_races_desktop_and_reconnects',
  'phone_write_excludes_full_access_and_all_device_surfaces',
  'workflow_offline_schedule_reopens_and_claims_once',
  'recurring_inspection_coalesces_offline_slots_and_replays_without_duplicate_claims',
  'archive_is_reversible_bounded_and_tamper_evident',
  'scoped_bot_isolates_profiles_history_tasks_and_memory_writes',
  'homes_follow_identity_and_preserve_user_files',
  'workflow_bot_templates_are_local_and_scoped_to_new_identities',
  'lead_agent_consumes_reports_extends_research_and_signs_off_once',
  'research_quota_switch_requires_authorized_peer_and_keeps_prior_attempt',
];
for (const name of required) assert.ok(tests.includes('::' + name + ' ... ok'), 'missing test ' + name);
const rows = Array.from(tests.matchAll(/ORCHESTRATOR_REPLAY (\{.+\})/g), m => JSON.parse(m[1]));
assert.deepEqual(rows.map(row => row.strategy), ['single','fixed','auto']);
for (const row of rows) {
  assert.equal(row.coverage, row.criteria);
  assert.equal(row.metrics.duplicates, 0);
  assert.equal(row.metrics.approvals, 0);
}
const report = { at: new Date().toISOString(), platform: process.platform, arch: process.arch,
  head:run('git','rev-parse','HEAD').trim(), dirty:!!run('git','status','--porcelain').trim(),
  gates: required, tests: tests.match(/test result: ok. .+/g), rows,
  limits:'Offline driver fixtures. Coverage measures expected report fields only. Missing costs are unknown. No signed installation or external action.' };
mkdirSync('target/orchestrator', { recursive:true });
const path = 'target/orchestrator/replay-' + Date.now() + '.json';
writeFileSync(path, JSON.stringify(report,null,2)+'\n');
console.log(path, report.tests);
console.table(rows.map(({strategy,elapsedMs,coverage,confirmations,metrics}) => ({
  strategy,elapsedMs,coverage,confirmations,...metrics,
})));
