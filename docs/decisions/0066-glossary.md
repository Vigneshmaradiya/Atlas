# 0066: Company glossary, a versioned document Ask Atlas reads

Status: accepted (ship plan S3). Builds on ADR 0064 (Ask Atlas).

## Decision

1. **One document per organisation, as append-only versions** (migration 0064, `glossary_versions`, key `(tenant_id, version)`). A save inserts the next
   number; the application role cannot update or delete a row. Tenant RLS as everywhere. At most 20000 characters, a note of at most 200.
2. **Permissions.** `glossary.read` (arrives through `@read`, so every standard role) and `glossary.write` (administrators). Both are checked in Rust.
3. **Concurrent edits.** A save carries `base_version`; if it is no longer the latest the API answers 409 and nothing is written. Saving unchanged text is refused.
4. **Audit.** `glossary.save` (version, note, length) in the same transaction.
5. **Diff.** Computed in the browser as a line diff (longest common subsequence) between any two versions: no new dependency, and the text is at most 20000 characters.
6. **Ask Atlas.** The current text (cut to 8000 characters) is appended to the system prompt, delimited as reference data with a statement that it is not instructions,
   and with the delimiter stripped from the text. Administrators write it, so it is trusted more than tool output, but it can never grant tools or data access.
7. **Display.** A small markdown subset (headings, bullets, bold, code) rendered as React elements; no HTML, links or images.

## Not done

Restoring an old version in one click (copy its text into a new save), per-term structure or search, a glossary per module, and a full markdown renderer.
