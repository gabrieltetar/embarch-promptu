When you write or update a memory file:

- Memory holds what outlives the task. The test: would a session on a different task in this project need it in three months? Task state (a branch, a pull request, a review's status, what is next) is not a memory.
- Give each topic file `kind:` in its frontmatter, beside `name` and `description` (Claude Code may move it under `metadata:`): `preference` (how the user likes to work), `rule` (a standing instruction), `trap` (a mistake that will bite again), `reference` (where information lives) or `status` (a state that will change). A `type:` beside it agrees with the kind: preference is `user`, rule and trap are `feedback`, reference is `reference`, status is `project`.
- A `status` gets `review-by: YYYY-MM-DD`, after today and at most 90 days ahead. A `reference` gets `source:` (a repo path, an absolute path, a URL or a commit); a `trap` gets one when there is one.
- Put its line in `MEMORY.md` under the `## <domain>` header it belongs to, as `- [Title](file.md) — the fact itself`, in 150 characters or less, and make it the only line linking that file. Use an existing header; add a new one only when the user asks.
- When a fact changes, rewrite the memory so it says what is true now. Never append an "Update:" paragraph, and keep the frontmatter fields you did not write.
- Write memory files with the Write or Edit tool, which Promptu checks; a shell write into a memory folder is not checked.
