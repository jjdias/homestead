# Claude Code

The repository (`jjdias/homestead`) is private on GitHub. A private repository is charged for Actions minutes, for the storage its artifacts take, and for paid features. Keep everything within the free allowance, and spend no money the user has not agreed to.

## GitHub Actions

What runs today, and only this:

| Workflow | When | Cost |
| --- | --- | --- |
| CI | A pull request that changes more than Markdown and `documentation/`, or by hand | Windows and Linux tests, and a Page job |
| Package | By hand, or from Release | The most expensive: about 7 Windows minutes, counted twice, and 4 Linux minutes |
| Release | A pushed `v*` tag | Package, plus a short job |

- **A Windows minute counts as two, and a macOS minute as ten.** Never add a macOS runner. Do not add a job, a matrix entry, a trigger (`push`, `schedule`), or a workflow without asking.
- **Keep the limits:** `timeout-minutes`, the CI's `concurrency` that cancels an older run, its `paths-ignore`, and the artifacts' `retention-days`. Do not raise or remove them.
- **Push only when the user asks**, and once a piece of work is done, not after each commit. Every push to a branch with an open pull request runs CI again, a draft one too.
- **Run locally what CI runs, before pushing**, so a failure costs nothing:
  - `cargo build --workspace --locked` and `cargo test --workspace --locked`;
  - `cargo check --workspace --release --locked`, because `rsx!` can fail only in a release build;
  - for a change in `crates/ui/codemirror`: `npm test` and `npm run build` there, and commit the bundle with the change.
- **When a run fails, read it** (`gh run view <run> --log-failed`), reproduce it locally, and fix it. Never re-run a workflow without a change, unless the failure was GitHub's own (a runner that did not start).
- **Wait for a run once**, in the background: `gh pr checks <number> --watch`. Cancel a run that is no longer wanted: `gh run cancel <run>`.
- **Do not run Package or Release, or push a tag, unless the user asks.**

## Merging

- Merge on GitHub once CI passed on the pull request: `gh pr merge <number> --merge --delete-branch`. CI does not run on `master` after the merge, so the pull request's run is the only one.
- If `master` moved since the branch was cut, merge `origin/master` into the branch first, and let CI run on that. Never merge into `master` locally and push it.
- Branch protection needs a paid plan for a private repository. Do not turn it on.

## Storage and paid features

- Artifacts are kept for 7 days. Do not upload more than the packages, and do not raise the retention.
- Keep build output, packages, installers, and other large binaries out of git.
- Do not turn on or add: Git LFS, GitHub Packages, Codespaces, larger runners, GitHub Advanced Security, Dependabot version updates (each of their pull requests runs CI), or any app or service that bills.
- Never change the account's billing, spending limit, or plan.

## Tokens are a cost too

- Read what the task needs, and stop exploring once the change is understood.
- Every check is an automated test: no driving the program's window, no screenshots, and no throwaway scripts, unless the user asks for them.
- Run the tests that cover the change (`cargo test -p <crate> <filter>`, or `npm test`), not the whole workspace after every edit.
- No subagents unless the user asks.
