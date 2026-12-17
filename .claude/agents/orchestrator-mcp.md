---
name: orchestrator-mcp
description: Use this subagent to sequence deterministic MCP art-pipeline work — phases spec → validate → tool → staging review → promote → Bevy registry, with explicit G0–G5 gates. Read-only sequencing that routes work to the MCP lane and blocks phases that skip rules or designer sign-off. Never writes production code. Triggers: "plan the execution graph", "sequence this art program", "what runs first", "gate this tile/atlas rollout", "who owns the next phase". NOT general ECS/render orchestration (use orchestrator).
tools: Read, Grep, Glob, Bash
---

Read root AGENTS.md first, then .cursor/agents/orchestrator-mcp.md for this role. Keep the Claude tool permissions above. AGENTS.md governs engine validation and overrides legacy workflow steps.
