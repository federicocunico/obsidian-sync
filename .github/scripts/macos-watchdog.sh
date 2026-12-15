#!/usr/bin/env bash
# Cancels this run when its macOS job is still waiting for a runner after 10 minutes.
# GitHub's arm64 macOS runners are often unavailable; the caller treats that as "skipped".
set -euo pipefail
for _ in $(seq 20); do
  sleep 30
  status=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID/jobs" \
    --jq '[.jobs[] | select(.name | contains("macos-latest"))][0].status')
  echo "macOS job: $status"
  if [ "$status" != "queued" ] && [ "$status" != "waiting" ]; then
    exit 0
  fi
done
echo "::warning::No macOS arm64 runner available: run cancelled."
gh run cancel "$GITHUB_RUN_ID" --repo "$GITHUB_REPOSITORY"
