# Development Workflow

Every implementation slice uses its own feature branch and independent worktree/clone. Do not implement directly on `main`.

## Branch Flow

```powershell
git fetch origin
git switch main
git pull --ff-only
git switch -c feature/<short-name>
```

Before committing:

```powershell
cargo fmt --all
cargo test -p <affected-crate>
cargo clippy -p <affected-crate> --all-targets -- -D warnings
git diff --check
```

Commit on the feature branch, push that branch, then integrate from `main` with an explicit merge:

```powershell
git switch main
git merge --no-ff feature/<short-name> -m "merge: <capability>"
git push origin main
```

## Agent Worktrees

Parallel agents work in separate clones under `.agents-workspaces/<agent>/`. Each clone:

1. pulls the latest `origin/main`;
2. creates one feature branch;
3. edits only its owned files;
4. runs and records its focused tests;
5. commits the result on that branch and reports the commit SHA.

The parent workspace is the integration authority. It alone resolves root manifest/lockfile conflicts, runs cross-feature regression, and merges to `main`.

## Current File Ownership

| Area | Owner |
|---|---|
| Root manifests, lockfile, integration | Integrator |
| `lawkb-engine` authority/workspace/generations | Authority lane |
| `lawkb-engine` retrieval/embedding | Retrieval lane |
| `lawkb-worker` protocol/parser | Ingest lane |
| `lawkb-llm` profiles/HTTP/SSE | Models lane |
| `lawkb-app`, `lawkb-cli`, `lawkb-desktop` | Client lane |
| Tests fixtures and `tools/eval.py` | Evaluation lane |

Changes spanning shared ownership must be small, explained in the commit, and merged only after the owner runs cross-feature tests.

