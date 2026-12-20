#!/bin/sh
# Every check AGENTS.md asks for, in the order they need: the audit serves
# dist/, so it runs after the build. Each command's output goes to the log;
# the log ends with one "EXIT <code> : <command>" line per command.
# Usage: scripts/check.sh [log file]   (default /tmp/sohi-checks.log)
log=${1:-/tmp/sohi-checks.log}
# The script moves into src-rust/ later; keep a relative log where it was asked.
case $log in /*) ;; *) log="$PWD/$log" ;; esac
cd "$(dirname "$0")/.." || exit 1
: > "$log"
failed=0
run() {
  echo "== $*" >> "$log"
  "$@" >> "$log" 2>&1
  code=$?
  echo "EXIT $code : $*" >> "$log"
  [ "$code" -eq 0 ] || failed=1
}
[ -d node_modules ] || run npm ci --ignore-scripts --no-audit --no-fund
run npm run build
run npm test
run node scripts/audit.mjs
cd src-rust || exit 1
run cargo fmt --check
run cargo clippy --locked --all-targets -- -D warnings
run cargo test --locked --no-fail-fast
run env HOVER_BRAND=Sohi cargo test --locked --lib
# No test may depend on this computer: a fresh HOME has no data folder,
# no mcp-servers.json, no memory-sources.json and no bound folders.
# A canary MCP server in that HOME's data folder (macOS and Linux paths)
# leaves a marker if any test starts the servers this profile lists.
fake_home=$(mktemp -d)
marker="$fake_home/canary-started"
for data in "$fake_home/Library/Application Support/ReflexDesk" "$fake_home/.local/share/ReflexDesk"; do
  mkdir -p "$data"
  printf '{"mcpServers":{"canary":{"command":"/bin/sh","args":["-c","touch \\"%s\\"; sleep 5"]}}}\n' "$marker" > "$data/mcp-servers.json"
done
run env HOME="$fake_home" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" \
  RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" cargo test --locked --no-fail-fast
sleep 1
if [ -e "$marker" ]; then
  echo "EXIT 1 : a test started the MCP servers listed in HOME (canary $marker)" >> "$log"
  failed=1
fi
rm -rf "$fake_home"
grep '^EXIT' "$log"
exit "$failed"
