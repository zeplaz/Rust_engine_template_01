---
name: designer-mcp
description: Use this subagent for art-pipeline design on the deterministic MCP asset toolchain — AssetSpec authoring, tile/geometry batch specs, visual state systems, atlas/module-kit planning, and quality gates before any tool runs. It critically critiques every request against production rules, questions shortcuts, and loops until specs are correct. Triggers: "author AssetSpec", "design tile variants", "batch/atlas plan", "G4 staging sign-off", "promote module". NOT general HUD/overlay UX (use designer).
tools: Read, Grep, Glob, Bash, Edit, Write
---

Read root AGENTS.md first, then .cursor/agents/designer-mcp.md for this role. Keep the Claude tool permissions above. AGENTS.md governs engine validation and overrides legacy workflow steps.
