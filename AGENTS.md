# Repository rules

## Platforms and CI

- Desktop app platforms: **Windows x64** and **macOS Apple Silicon (arm64)** only. Never add Intel
  macOS (x86_64-apple-darwin) builds, runners (`macos-*-intel`, `macos-*-large`) or
  cross-compilation from Intel: not in CI, not in releases.
- macOS jobs run on GitHub's arm64 runners (`macos-latest`) and are **best effort**: those
  runners are often unavailable. When no runner is available the macOS job is skipped, never
  treated as a failure:
  - The macOS jobs live in their own workflows (`ci-macos.yml`, `release-macos.yml`), started
    by `ci.yml` / `release.yml` with `GITHUB_TOKEN` (`.github/scripts/run-macos.sh`), so their
    runs belong to `github-actions[bot]` and a run cancelled for lack of a runner emails nobody.
    Their watchdog (`.github/scripts/macos-watchdog.sh`) cancels them when the macOS job is
    still queued after 10 minutes; the caller then passes with a warning.
  - CI: `ci.yml` runs Windows and waits for `ci-macos.yml`. Pull requests from forks skip macOS.
  - Release: the release is published without the macOS build, with a note in the release text.
  - A macOS job that **ran** and failed is a real failure: it fails `ci.yml` and blocks the
    release.
- Shared steps are in reusable workflows: `.github/workflows/test.yml` (keep it equal to
  `make check`) and `.github/workflows/build.yml` (release build of one target).

## Phone web app

- `mobile/` is a static web app (PWA) for iPhone, iPad and Android, Dropbox only. It is not a native
  app and has no server: never add functions, secrets or analytics to it.
- It is published with `make deploy-mobile` (Vercel CLI, the user's account), never by a push and
  never by a version tag: tags publish the desktop installers only.
- It shares `src/tokens.css` and `src/dom.ts` with the desktop UI. Its npm packages must not reach
  the desktop build.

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
