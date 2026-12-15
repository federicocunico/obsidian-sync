#!/usr/bin/env bash
# Usage: run-macos.sh <workflow file> <git ref to run it on> [input=value ...]
#
# Starts a macOS workflow with this run's GITHUB_TOKEN, so the run belongs to github-actions[bot]:
# when no macOS runner is free and the run is cancelled, GitHub emails nobody. Then waits for it:
#   - success                         -> result=ran
#   - cancelled before any step ran   -> result=skipped (no runner: best effort, not a failure)
#   - anything else                   -> this step fails (macOS ran and failed: a real failure)
# Writes `result` to $GITHUB_OUTPUT. Needs `actions: write` and GH_TOKEN.
set -euo pipefail

workflow=$1 ref=$2
shift 2
repo=$GITHUB_REPOSITORY
# Unique per run attempt; the macOS workflow puts it in its run name so we can find the run.
key="$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"

args=(-f "key=$key")
for kv in "$@"; do args+=(-f "$kv"); done
gh workflow run "$workflow" --repo "$repo" --ref "$ref" "${args[@]}"

id=
for _ in $(seq 30); do
  sleep 10
  id=$(gh run list --repo "$repo" --workflow "$workflow" --event workflow_dispatch --limit 30 \
    --json databaseId,displayTitle |
    jq -r --arg k "[$key]" '[.[] | select(.displayTitle | endswith($k))][0].databaseId // empty')
  [ -n "$id" ] && break
done
if [ -z "$id" ]; then
  echo "::error::Started $workflow but could not find its run."
  exit 1
fi
echo "macOS run: https://github.com/$repo/actions/runs/$id"

# Up to 3 hours: the macOS workflow's own watchdog cancels it after 10 minutes without a runner.
for _ in $(seq 1080); do
  status=$(gh run view "$id" --repo "$repo" --json status --jq .status)
  [ "$status" = completed ] && break
  sleep 10
done

conclusion=$(gh run view "$id" --repo "$repo" --json conclusion --jq .conclusion)
steps=$(gh api "repos/$repo/actions/runs/$id/jobs" \
  --jq '[.jobs[] | select(.name | contains("macos-latest"))][0].steps | length')
echo "macOS run $id: ${status:-?} / $conclusion (macOS job steps: $steps)"

out=${GITHUB_OUTPUT:-/dev/null}
if [ "$conclusion" = success ]; then
  echo "result=ran" >> "$out"
elif [ "$conclusion" = cancelled ] && [ "${steps:-0}" -eq 0 ]; then
  echo "::warning::No macOS arm64 runner available: macOS skipped (run $id)."
  echo "result=skipped" >> "$out"
else
  echo "::error::The macOS run failed: https://github.com/$repo/actions/runs/$id"
  exit 1
fi
