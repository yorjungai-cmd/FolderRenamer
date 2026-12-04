## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

When the user types `/graphify`, invoke the `skill` tool with `skill: "graphify"` before doing anything else.

Rules:
- For codebase questions, first run `graphify query "<question>"` when graphify-out/graph.json exists. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- Dirty graphify-out/ files are expected after hooks or incremental updates; dirty graph files are not a reason to skip graphify. Only skip graphify if the task is about stale or incorrect graph output, or the user explicitly says not to use it.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).

## Proportional workflow

Keep the process proportional to the request. User instructions in this section
override generic skills that require brainstorming, design documents, plans,
worktrees, subagents, or multiple review rounds for every change.

For small, low-risk fixes or requests:

- Diagnose the root cause, make the change directly, and verify it.
- Do not create a design spec or implementation plan unless the user asks.
- Do not create a worktree or use subagents unless the user asks.
- Do not add process-only commits or request repeated approval.
- Run focused tests while developing, then run the full relevant suite once.
- Build/package only when needed to verify the reported behavior.
- Prefer completing the fix in one continuous turn.

### Use the small workflow when

- The request is clear and has one obvious success condition.
- The change is localized to roughly 1-3 files or one component.
- It does not change architecture, public APIs, persisted data, security,
  payments, authentication, or deployment infrastructure.
- Failure is easy to detect and reverse.
- Focused tests plus one full relevant test run provide sufficient confidence.
- Examples: fix an icon, typo, styling defect, parser edge case, small UI bug,
  build flag, or isolated regression.

Small workflow:

1. Inspect and reproduce or identify the root cause.
2. Make the smallest direct change.
3. Run focused verification.
4. Run the full relevant suite once when appropriate.
5. Build, publish, or push only when requested or required for verification.

### Use the full workflow when

- Requirements are ambiguous and choosing incorrectly would cause meaningful
  rework.
- The change spans several components or independent subsystems.
- It changes architecture, public contracts, persisted data, migrations,
  authentication, authorization, security, payments, release infrastructure,
  or other high-impact behavior.
- The work is difficult to reverse or has a large user-facing blast radius.
- Multiple engineers or agents need coordinated ownership.
- The user explicitly asks for a plan, design document, worktree, subagents,
  extensive review, or a pull request workflow.

Full workflow may include clarification, design alternatives, a written plan,
an isolated worktree, test-driven implementation, staged reviews, full
regression testing, packaging, and integration steps.

### Default decision

When uncertain, start with the small workflow. Escalate to the full workflow
only after discovering concrete complexity or risk, and briefly tell the user
why escalation is necessary. Do not escalate merely because a generic skill
offers a more elaborate process.
