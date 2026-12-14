# Repository rules

## Platforms and CI

- Supported platforms: **Windows x64** and **macOS Apple Silicon (arm64)** only. Never add Intel
  macOS (x86_64-apple-darwin) builds, runners (`macos-*-intel`, `macos-*-large`) or
  cross-compilation from Intel: not in CI, not in releases.
- macOS jobs run on GitHub's arm64 runners (`macos-latest`) and are **best effort**: those
  runners are often unavailable. When no runner is available the macOS job is skipped, never
  treated as a failure:
  - CI: macOS tests live in `ci-macos.yml`, whose watchdog cancels the run when the job is still
    queued after 10 minutes. `ci.yml` (Windows) is the required check.
  - Release: the release is published without the macOS build, with a note in the release text.
  - A macOS job that **ran** and failed is a real failure: it fails CI and blocks the release.
- Shared test steps are in `.github/workflows/test.yml` (reusable); keep them equal to
  `make check`.

## Local workflow

- `make help` lists the targets: `make check` runs the CI checks, `make installer` builds the
  local installers into `installers/` (git-ignored, emptied first) and then deletes
  `src-tauri/target` and `dist/` to free disk space (`KEEP_TARGET=1` keeps them),
  `make release VERSION=X.Y.Z` tags a release.
- Local builds (`make dev`, `make build`, `make installer`) take the app version from the latest
  `vX.Y.Z` tag, not from the manifests (the release workflow stamps the tag's version only in CI).
  Override with `APP_VERSION=…`.
- A run is green only when the **run's** conclusion is success, not just individual jobs: check
  with `make ci-status` / `gh run view <id> --json conclusion`.
