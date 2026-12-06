---
name: adr
description: Draft a fork Architecture Decision Record in docs/fork/adr/ — Proposed status, two
  designs compared, upstream-merge cost, and an executable verification rule.
argument-hint: "<kebab-slug> [context]"
disable-model-invocation: true
---

# Draft an Architecture Decision Record

Input: `$ARGUMENTS`

## Existing ADRs
!`ls -1 docs/fork/adr/*.md 2>/dev/null || echo "(none)"`

An ADR records one structural decision for this fork: a module boundary, a persisted shape, where
state lives, how a fork feature hooks into upstream code. Feature behaviour belongs in
`docs/fork/specs/`; an ADR explains a choice that outlives one feature or that a spec's decisions
section would bury.

## Steps

1. **Number it.** Take the next 4-digit `NNNN` after the highest file in `docs/fork/adr/`
   (`0001` if there is none). File: `docs/fork/adr/NNNN-<kebab-slug>.md`.
2. **Ground it in the repo.** Read the related spec in `docs/fork/specs/`, `docs/fork/RESEARCH.md`,
   existing ADRs, `docs/fork/UPSTREAM-SYNC.md` and the code involved. Grep for every file, function
   and path you cite; don't describe code from memory. Apply `.claude/rules/software-design.md`.
3. **Write the ADR** with these sections:
   - `Status: Proposed` and the date. Never write `Accepted`: only the user promotes an ADR
     (to `Accepted`, `Rejected` or `Superseded by NNNN`).
   - **Context** — the concrete driver, the constraints (fork rules in `.claude/CLAUDE.md`,
     dependency direction in `.claude/rules/architecture.md`, on-disk compatibility in
     `.claude/rules/dsl-changes.md` where relevant) and what is out of scope.
   - **Options compared** — at least two genuinely different designs, each sketched as its
     interface (signatures, files, data shape). Compare them in one table:

     | | Option A | Option B |
     |---|---|---|
     | Interface simplicity / depth | | |
     | What it hides | | |
     | Change amplification | | |
     | Upstream-merge cost (new files vs. hook points) | | |
     | Trade-offs / risks | | |

   - **Decision** — the chosen design in one unambiguous paragraph, and why it beat the others.
   - **Consequences** — positive, negative, migration work, and every upstream file it adds as a
     hook point.
   - **Verification rule** — the exact check that enforces the decision: a Jest spec path, an
     e2e spec, a `grep` that must return nothing, an ESLint rule, or a `/code-review` lens item.
     "Reviewers will check" is not a rule.
4. **Index it.** Add a row to the table in `docs/fork/adr/README.md`
   (`| NNNN | title | Proposed | YYYY-MM-DD |`).
5. **Don't change code.** Reply with the file path, a three-line summary and the questions the
   user must answer before accepting it.

Write in the language of the request; existing fork docs are in Chinese.
