# shellcheck shell=bash
# Shared loader for scripts/deployments.env — source this, do not execute it.
#
# The tracked file in the repo is scripts/deployments.env.example; the real
# scripts/deployments.env is gitignored (phase1/deploy.sh and gate/deploy_gate.sh
# rewrite it in place with freshly-deployed ids). On a fresh clone it does not
# exist yet, so a bare `source .../deployments.env` under `set -euo pipefail` dies
# with bash's cryptic "No such file or directory" before the script prints anything.
# This loader turns that into an actionable message.
#
# Requires the caller to have set `root` to the repo root before sourcing.

_deployments_envf="${root:?set \$root to the repo root before sourcing deployments_env.sh}/scripts/deployments.env"
if [[ ! -f "$_deployments_envf" ]]; then
  echo "missing $_deployments_envf" >&2
  echo "  copy scripts/deployments.env.example to scripts/deployments.env and fill in your deployed ids:" >&2
  echo "    cp scripts/deployments.env.example scripts/deployments.env" >&2
  exit 1
fi
# shellcheck disable=SC1090,SC1091  # sourced path is a runtime variable
source "$_deployments_envf"
