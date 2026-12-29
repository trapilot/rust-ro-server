---
name: ro-preRE-research
description: Research Ragnarok Online pre-renewal mechanics (formulas, skills, mobs, items, packets) from rAthena and approved sources. Use when a task needs original RO behavior as reference before changing or converting it.
visibility: workspace
visible-to:
  - workspace-members
config:
  scope: workspace
  tags:
    - ro
    - ro-prere
    - game-design
---

Adapted from `rust-ro-server/.claude/skills/game-mechanics-research.md`.

## Sources, in order

1. rAthena source and docs. If not present, shallow-clone into the task dir (read only):
   `git clone --depth 1 https://github.com/rathena/rathena ../rathena`
   Look in `rathena/doc`, `rathena/src/map/*.cpp`, `rathena/db/pre-re/`.
2. https://irowiki.org/classic
3. https://ragnarokresearchlab.github.io/game-mechanics
4. https://ro.kokotewa.com
5. https://github.com/HerculesWS/Hercules/wiki

## Rules

- Never use renewal content (`db/re/`, "RE", "Renewal", post-2010 balance) unless the task says so.
  When a source mixes both, extract only pre-re and say so.
- Cite the file and line or URL for every formula you bring back.
- Put findings in the issue comment or in `rust-ro-server/docs/notes/` if the task asks for a doc.
