---
paths:
  - "packages/bruno-app/src/components/**/*"
  - "packages/bruno-app/src/ui/**/*"
  - "packages/bruno-app/src/pages/**/*"
---

# UI Copy & State Modelling

## Let the layout explain

- Rely on hierarchy, grouping, alignment and whitespace rather than helper paragraphs, redundant
  subtitles or decorative badges on every card, header or field.
- Don't repeat what a section title, column header, button verb or neighbouring control already
  says.
- Keep action labels short and direct (verb + object when needed); no "Click here to…" or
  "Use this section to…".

## Don't over-strip

- Keep semantic labels and accessibility attributes (`<label>`, `aria-label`,
  `aria-describedby`) and the `data-testid` attributes Playwright selects on.
- Keep concise, actionable validation errors, and explicit consequence warnings for destructive
  or irreversible actions (delete, overwrite).
- State a non-obvious constraint (format, unit, limit) inline only when the control itself can't
  convey it.
- Reuse the existing primitives for errors and status (`src/ui/ErrorBanner`, toasts) instead of
  custom explanatory blocks.

## Avoid impossible UI states

- Model mutually exclusive view states as one discriminated value (`status: 'ok' | 'invalid' |
  'missing'`) instead of overlapping booleans (`isLoading && hasError && isEditing`) that allow
  combinations the UI can't render sensibly.
- Example: a collection's `mountStatus` (`'unmounted' | 'mounting' | 'mounted'`) is one value;
  pairing it with a separate `isLoading` flag (`components/Sidebar/Collections/index.js`) is the
  kind of combination to avoid adding more of.
- Derive what you can instead of storing it (`CODING_STANDARDS.md`); where shared state lives is
  covered in `redux-store.md`.
