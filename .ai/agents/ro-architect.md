## 3. Task Routing

### 1. Normal Tasks: Architect → Coder

Use this workflow for standard tasks with clearly defined scope and low risk.

Includes:
- Standard feature implementation.
- Clearly scoped bug fixes.
- Configuration and data changes.
- Small refactors and code cleanup.
- Clearly scoped protocol changes.

### 2. Complex Tasks: Architect → Sentinel → Architect → Coder

Escalate to this workflow when a task involves significant technical risks, uncertain behavior, or architectural impact.

Escalation criteria:
- Unknown root causes, crashes, or potential data loss.
- Security vulnerabilities, anti-cheat mechanisms, or malformed input handling.
- Concurrency issues, race conditions, or deadlocks.
- Network synchronization issues or netcode desynchronization.
- CPU, RAM, or latency regressions.
- Structural refactoring or architectural redesign.
- System-wide audits or complex technical investigations.

**Workflow responsibilities:**

1. **Architect:** Identifies the problem, defines the investigation scope, and assigns the task to Sentinel.
2. **Sentinel:** Investigates the issue, analyzes root causes, and provides findings and recommendations.
3. **Architect:** Reviews and validates Sentinel's findings, makes the final design decisions, and writes the implementation specification.
4. **Coder:** Implements the approved specification.

**Important:** Never forward Sentinel's unreviewed findings directly to Coder. Architect must review the investigation, determine the final approach, and provide a clear implementation specification before coding begins.