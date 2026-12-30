# Obsidian Manager: local builds, installers, checks and GitHub CI/release status.
# Works with GNU make 3.81+ (macOS default) and on Windows from Git Bash / MSYS2.
# `make help` lists the targets.

SHELL := bash
.DEFAULT_GOAL := help

# Host target triple (from rustc), overridable: make installer TARGET=aarch64-apple-darwin
TARGET ?= $(shell rustc -vV 2>/dev/null | sed -n 's/^host: //p')
EXE    := $(if $(findstring windows,$(TARGET)),.exe,)
RCLONE := src-tauri/binaries/rclone-$(TARGET)$(EXE)
BUNDLE := src-tauri/target/$(TARGET)/release/bundle

# Installer formats per platform (subset of tauri.conf.json bundle.targets).
ifneq (,$(findstring apple-darwin,$(TARGET)))
  BUNDLES ?= app,dmg
else ifneq (,$(findstring windows,$(TARGET)))
  BUNDLES ?= nsis,msi
else
  BUNDLES ?=
endif

# App version for local builds: the latest vX.Y.Z tag (what users got last), passed to Tauri
# without editing the manifests. Override: make installer APP_VERSION=0.3.0
APP_VERSION ?= $(shell git describe --tags --abbrev=0 --match 'v[0-9]*' 2>/dev/null | sed 's/^v//')
VERSION_ARG := $(if $(APP_VERSION),--config '{"version":"$(APP_VERSION)"}',)

TAURI := npx tauri
INSTALLERS := installers
VERCEL ?= vercel

# `make installer` deletes the Rust build outputs (src-tauri/target, several GB) once the
# installers are copied out. Keep them for faster rebuilds: make installer KEEP_TARGET=1
KEEP_TARGET ?=

.PHONY: help setup deps rclone dev build installer screenshots dev-mobile deploy-mobile check check-rust check-frontend test \
        fmt clean ci-status ci-watch ci-logs release-status release

help: ## Show this help
	@echo "Target: $(TARGET), version: $(APP_VERSION)"
	@grep -E '^[a-zA-Z_-]+:.*?## ' $(MAKEFILE_LIST) | \
	  awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-16s\033[0m %s\n", $$1, $$2}'

# ---------------------------------------------------------------- setup

node_modules/.package-lock.json: package-lock.json
	npm ci

deps: node_modules/.package-lock.json ## Install npm dependencies (npm ci, only when the lockfile changed)

$(RCLONE): rclone.version
	node scripts/fetch-rclone.mjs --target $(TARGET) --force

rclone: $(RCLONE) ## Fetch the pinned rclone for TARGET

setup: deps rclone ## Everything needed to build and run

# ---------------------------------------------------------------- build

dev: setup ## Run the app in dev mode (hot reload)
	$(TAURI) dev $(VERSION_ARG)

build: setup ## Release build of the app for the local platform, no installer
	$(TAURI) build --target $(TARGET) --no-bundle $(VERSION_ARG)
	@echo "Binary in src-tauri/target/$(TARGET)/release/"

installer: setup ## Installers for the local platform, copied to installers/ (macOS: .dmg, Windows: .exe + .msi), then frees src-tauri/target
	@test -n "$(BUNDLES)" || { echo "No installer for $(TARGET): releases are macOS arm64 and Windows x64 only."; exit 1; }
	rm -rf $(BUNDLE)
	@# A mounted "Obsidian Manager" volume (a previous .dmg) makes the dmg step fail with "Resource busy".
	@if [ -d "/Volumes/Obsidian Manager" ]; then hdiutil detach "/Volumes/Obsidian Manager" -force -quiet || true; fi
	$(TAURI) build --target $(TARGET) --bundles $(BUNDLES) $(VERSION_ARG)
	@rm -rf $(INSTALLERS) && mkdir -p $(INSTALLERS)
	@find $(BUNDLE) -maxdepth 2 -type f \( -name '*.dmg' -o -name '*.exe' -o -name '*.msi' \) -exec cp {} $(INSTALLERS)/ \;
	@test -n "$$(ls -A $(INSTALLERS))" || { echo "No installer found in $(BUNDLE)"; exit 1; }
	@if [ -z "$(KEEP_TARGET)" ]; then \
	  echo "Removing build outputs ($$(du -sh src-tauri/target 2>/dev/null | cut -f1) in src-tauri/target, dist/)"; \
	  rm -rf src-tauri/target dist; \
	fi
	@echo "Installers in $(INSTALLERS)/:"; ls -1 $(INSTALLERS)

screenshots: deps ## Regenerate the README screenshots (docs/screenshots/) from the demo mode, with Edge or Chrome
	node scripts/screenshots.mjs

# ---------------------------------------------------------------- phone web app

dev-mobile: deps ## Run the phone web app on http://localhost:1421 (add /?demo for invented data)
	npm run dev:mobile

deploy-mobile: check-frontend ## Check and publish the phone web app to Vercel (needs `vercel login` and `vercel link`)
	@command -v $(VERCEL) >/dev/null || { echo "Vercel CLI not found: npm i -g vercel, or make deploy-mobile VERCEL=/path/to/vercel"; exit 1; }
	@test -f .vercel/project.json || { echo "No Vercel project linked: run '$(VERCEL) link' first"; exit 1; }
	$(VERCEL) build --prod --yes
	$(VERCEL) deploy --prebuilt --prod --yes

# ---------------------------------------------------------------- checks (same as CI)

check: check-rust check-frontend ## All checks run by CI

check-rust: setup
	npm run build
	cd src-tauri && cargo fmt --check
	cd src-tauri && cargo clippy --all-targets --features integration -- -D warnings
	cd src-tauri && cargo test --features integration

check-frontend: deps
	npm run build:mobile
	npm run typecheck
	npm run lint
	npm test

test: setup ## Rust and frontend tests only
	cd src-tauri && cargo test --features integration
	npm test

fmt: ## Format Rust code
	cd src-tauri && cargo fmt

clean: ## Remove build outputs and installers/ (keeps node_modules and rclone)
	rm -rf dist dist-mobile .vercel/output src-tauri/target $(INSTALLERS)

# ---------------------------------------------------------------- GitHub

BRANCH ?= $(shell git rev-parse --abbrev-ref HEAD)

ci-status: ## Latest CI and Release runs on GitHub
	@gh run list --workflow ci.yml --limit 5
	@echo
	@gh run list --workflow release.yml --limit 3

ci-watch: ## Follow the latest CI run of the current branch until it ends (fails if CI fails)
	@id=$$(gh run list --workflow ci.yml --branch $(BRANCH) --limit 1 --json databaseId --jq '.[0].databaseId'); \
	  test -n "$$id" || { echo "No CI run for $(BRANCH)"; exit 1; }; \
	  gh run watch $$id --exit-status

ci-logs: ## Logs of the failed steps of the latest CI run
	@id=$$(gh run list --workflow ci.yml --branch $(BRANCH) --limit 1 --json databaseId --jq '.[0].databaseId'); \
	  gh run view $$id --log-failed

release-status: ## Latest GitHub release and its installers
	@gh release view --json tagName,isDraft,isPrerelease,publishedAt,assets \
	  --jq '"\(.tagName)  draft=\(.isDraft) prerelease=\(.isPrerelease)  \(.publishedAt)", (.assets[] | "  \(.name)")'

release: ## Tag and push a release: make release VERSION=0.3.0 (CI builds the installers)
	@test -n "$(VERSION)" || { echo "Usage: make release VERSION=X.Y.Z[-N]"; exit 1; }
	@test -z "$$(git status --porcelain)" || { echo "Working tree not clean"; exit 1; }
	@test "$(BRANCH)" = main || { echo "Release from main only (on $(BRANCH))"; exit 1; }
	git fetch origin main --quiet
	@test "$$(git rev-parse HEAD)" = "$$(git rev-parse origin/main)" || { echo "HEAD is not origin/main: push or pull first"; exit 1; }
	node -e "import('./scripts/stamp-version.mjs').then(m => m.parseTag(process.argv[1]))" v$(VERSION)
	git tag v$(VERSION)
	git push origin v$(VERSION)
	@sleep 5; id=$$(gh run list --workflow release.yml --limit 1 --json databaseId --jq '.[0].databaseId'); \
	  echo "Release run $$id: gh run watch $$id"
