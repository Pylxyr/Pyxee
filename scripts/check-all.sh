#!/usr/bin/env bash
# Every check a commit needs, with short output: one line per check, and only the lines that explain a failure.
# Full logs are kept in target/check-all/<name>.log for when the short form is not enough.
#   scripts/check-all.sh            all checks
#   scripts/check-all.sh rust       fmt, clippy, cargo test, cargo deny
#   scripts/check-all.sh ui         npm test, svelte-check, build
#   scripts/check-all.sh py         the scripts' own tests
set -u
cd "$(dirname "$0")/.."
logs=target/check-all
mkdir -p "$logs"
what=${1:-all}
failed=0

# run NAME FILTER COMMAND...: FILTER is an rg pattern for the lines worth showing when it fails.
run() {
  local name=$1 filter=$2
  shift 2
  local log="$logs/$name.log" start=$SECONDS
  if "$@" >"$log" 2>&1; then
    echo "PASS $name ($((SECONDS - start))s)"
  else
    failed=1
    echo "FAIL $name ($((SECONDS - start))s), log: $log"
    if command -v rg >/dev/null; then rg -n -e "$filter" "$log"; else grep -nE -e "$filter" "$log"; fi | head -40 | cut -c1-240
  fi
}

if [[ $what == all || $what == rust ]]; then
  run fmt '^Diff in|^[-+]' cargo fmt --all --check
  run clippy '^(error|warning)|^\s+-->' cargo clippy --workspace --all-targets -- -D warnings
  run test 'FAILED|panicked at|^error|assertion|wanted|left:|right:' cargo test --workspace
  run deny '^error|^\s+=|failed' cargo deny check
fi
if [[ $what == all || $what == ui ]]; then
  run ui-test 'FAIL|×|AssertionError|Error:|Expected|Received' npm --prefix ui test
  run svelte-check 'ERROR|WARNING' npx --prefix ui svelte-check --workspace ui --threshold warning
  run ui-build 'error|Error' npm --prefix ui run build
fi
if [[ $what == all || $what == py ]]; then
  run py-tests 'FAIL|Error|assert' python -m unittest discover -s scripts/tests
fi
exit $failed
