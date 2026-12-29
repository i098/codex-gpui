#!/usr/bin/env bash
set -uo pipefail
echo "runner: $(hostname) $RUNNER_NAME"; df -h . /tmp
log=$(mktemp /tmp/macos-app-tests.XXXXXX)
failed=""
cargo test --locked -p app --test app_tests --no-run 2>&1 | tee -a "$log" || { rm -f "$log"; exit 1; }
while read -r t; do
  [ -n "$t" ] || continue
  perl -e 'alarm 900; exec @ARGV' cargo test --locked -p app --test app_tests -- "${t}::" --test-threads=1 2>&1 | tee -a "$log" || failed="$failed $t"
done
rm -f target/debug/deps/app_tests-*
awk '/^test result/ {p+=$4; f+=$6} END {print "macOS app tests passed=" p " failed=" f}' "$log"
rm -f "$log"
if [ -n "$failed" ]; then echo "failed targets:$failed"; exit 1; fi
