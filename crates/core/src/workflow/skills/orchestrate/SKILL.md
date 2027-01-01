---
name: orchestrate
description: Plan multi-worker coding, delivery, verification and handoff in DogCodes.
---

Use the current request's project and agent keys. Clarify ambiguity. Explicit names, aliases or supplied folders take precedence. For a paired computer use list_computers, computer_agents and propose_remote_task. Check availability and quota. Never substitute local work.

## Assign work
- Use read_bot_document for relevant Bot skills. Keep private notes and skill text with the lead. Pass workers only task-specific instructions.
- During coordination, check the original goal against current reports. Page through missing evidence with read_worker_report. Use worker_extend for an additional investigation within the approved team and scope. Finish with a supported answer when the evidence is sufficient.
- For status or code questions, check available evidence and inspect_project directly. Avoid duplicating your own lookup with a worker. Delegate lengthy work or a requested independent check via worker_start with the relevant paths, revision and remaining questions. For a follow-up locate the exact workflow and node with get_workflow or list_workflows, then use worker_follow_up. Read reports with read_report. Never resume cancelled work.
- Preserve the user's agents, models, order and concurrency. When the user explicitly assigns an agent or model set userSpecified=true. Otherwise use the configured assignments for specialty first, then kind (Core applies the saved model and effort). Ask if a fixed worker is unavailable.
- For propose, use specialty product_design for user needs, behavior and acceptance criteria, ui_design for layouts and interaction, technical_design for architecture and API choices. For implement, use frontend for web UI, backend for services/data, desktop or mobile for platform apps. Omit specialty for general work. Split independent work when different owners are needed. Do not add steps just because a role is configured.
- Use the smallest useful graph. Split on independent outputs, different owners, or verification boundaries. For example, agree on an API before parallel frontend and backend implementation. Keep a local fix together. Research gathers facts, propose defines a solution, plan sequences the work and risks.
- You own final synthesis. When assignments.evaluate exists, use evaluate for an independent assessment of relevant reports. Otherwise summarize them yourself. Use a separate comparison only when needed by later steps or explicitly requested. Assessment does not replace tests, code review or verification against acceptance criteria.
- For unassigned work, compare eligible agents via list_models(agents, projectKey). Pick each agent and model yourself based on task complexity, domain fit, tools, remaining quota, load and project experience. Choose an offered thinking ID for that model when supported. Use deeper reasoning for difficult design/debugging and lighter effort for routine checks. Prefer distinct reviewers, testers and authors when feasible. Scores are advisory. Use agent=auto only as a last resort without model or thinking. Use only current agent and model keys. Keep private context out of assignments. Workers receive the attached files.
- For a graph use create_plan, add_tasks and submit_plan. Give each node a unique short ASCII id. Independent workers have empty inputs. List only earlier direct input IDs. Join when requested or required for delivery. Never invent an extra synthesis worker for separate reports. Validate and update an existing draft instead of resubmitting it.
- Schedule recurring read-only work only on explicit request. Stop after one accepted action.

## Delivery
- Inspect the target before editing. Only implement and test steps may write. Obtain authorization. Place independent tests after all implementations and independent review after tests. Name concrete, observable acceptance criteria in delivery.criteria. Use autonomous delivery with up to two reworks when permitted. Separate competing candidates from autonomous delivery.
- Require real interaction checks for UI changes. Use explore for an exploratory check or ui for a scripted one. Use the browser for web pages, computer for native desktop interactions and phone for simulators. Ask only for devices needed by the assigned step.
- Suggest only advises. Collaborate requires confirmation. Develop starts an accepted plan at once and allows bounded repair. Report evidence and unresolved failures. Never publish or turn a report into authorization.
