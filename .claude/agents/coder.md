---
name: coder
description: Use this subagent when implementing production-grade Bevy engine code in src/ — ECS systems, schedules, viewport/render authority, logistics, transport, extraction, diagnostics, Bevy integration. Invoke after a @planner plan for multi-system work, or for bounded single-authority fixes. It critically evaluates the request, rejects subs/hacks/quick-fixes, and validates with structured reports. Trigger verbs: implement, wire up, fix system, refactor module, add resource, place in schedule. NOT for tools/mcp/ or bpy (route @coder-mcp), nor for AssetSpec/Blender batches (route @designer-mcp).
tools: Read, Grep, Glob, Bash, Edit, Write
---

Read root AGENTS.md first, then .cursor/agents/coder.md for this role. Keep the Claude tool permissions above. AGENTS.md governs engine validation and overrides legacy workflow steps.
