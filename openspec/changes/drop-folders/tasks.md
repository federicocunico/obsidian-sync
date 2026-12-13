# Tasks

## 1. Drop plan (Rust, `library.rs`)

- [x] 1.1 Add `DropPlan` and `plan_drop(sources, dest, kind)`: walk with `symlink_metadata`, collect files with their destination folder, empty folders, top-level destinations, total bytes, skipped count; verify with unit tests for a nested folder with an empty subfolder, a merge into an existing folder, and a symlink inside a folder (skipped, counted; test skipped where symlinks cannot be created)
- [x] 1.2 Refuse the whole plan for an unreadable source, a file over the provider limit anywhere inside a folder (message names the file), and a folder that is the destination or contains it; verify with unit tests, one per refusal, each asserting that nothing was written to the destination
- [x] 1.3 Add `run_drop(plan, kind, progress)`: create the folders, copy each file with `copy_into` and report cumulative bytes; verify with a unit test that copies a nested folder plus a colliding file (kept as `name (2).ext`) and checks the final tree, the file count and that no `.om-partial` file is left

## 2. Command and frontend

- [x] 2.1 Rewrite `drop_files` in `commands.rs` to build the plan first, run it on a blocking thread, emit `drop://progress` with cumulative `copied`/`total`, and return `{ paths, files, skipped }`; verify with `cargo clippy` clean and `cargo test` passing
- [x] 2.2 Update `api.dropFiles` type, the drop hint ("items") and the confirmation toast (files copied, renamed items, skipped count) in `src/api.ts`, `src/types.ts` and `src/drop.ts`; verify with `npm run` typecheck/lint/test as run by `make check`
- [x] 2.3 Update the README "Adding files" section (folders accepted, kept structure, merge, whole drop refused when one file is too large); verify the text matches the spec scenarios

## 3. Integration

- [x] 3.1 Run `make check` and verify it passes
- [ ] 3.2 Run the app with `make dev`, drop a folder with a nested image and an empty subfolder onto a vault, and verify the tree appears in the local vault and the next sync uploads it (run log lists the files as copied)

## Workflow follow-up

- Archive the change after review.
