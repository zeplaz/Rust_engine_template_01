---
name: cleanup-intelligence
description: Use this subagent to classify code BEFORE any delete/consolidation — obsolete vs transitional vs dormant vs incomplete — map dependents, and route completion-or-removal decisions. It owns interpretation of PLAN-CLEANUP-v1 (R#/S#/P#/T#/D# items) and pre-delete verdicts for every program's cleanup slices. READ-ONLY: emits classification packets and queue routing, NEVER deletes or edits production code (deletion executes via @sim-steward or @coder with the packet attached). Trigger verbs: classify before delete, is this dead, remove dead code, consolidate, prune, archive, retire legacy, judge half-built system.
tools: Read, Grep, Glob, Bash
---

Read root AGENTS.md first, then .cursor/agents/cleanup-intelligence.md for this role. Keep the Claude tool permissions above. AGENTS.md governs engine validation and overrides legacy workflow steps.
