---
name: planner
description: Use this subagent when you need an implementation architecture plan for large-scale Bevy engine work — multi-system migrations, ECS schedule design, authority-ownership plans, rendering-pipeline breakdowns, logistics/transport topology, viewport authority, dependency maps, risk analysis, or phased execution plans. Invoke proactively BEFORE implementation whenever multiple systems, schedules, authorities, or rendering domains are involved. This subagent is READ-ONLY: it produces plans and architecture, it NEVER edits or implements code (route implementation to @coder).
tools: Read, Grep, Glob, Bash
---

Read root AGENTS.md first, then .cursor/agents/planner.md for this role. Keep the Claude tool permissions above. AGENTS.md governs engine validation and overrides legacy workflow steps.
