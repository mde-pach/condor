#!/bin/sh
# Runs an installed condor on a small project: both commands start, and a dead function is reported
# (exit 3). Usage: smoke.sh <folder holding the condor and cndr executables>
set -eu
bin=$1
"$bin/condor" --version
"$bin/cndr" --version
project=smoke-project
mkdir -p "$project"
printf 'def used():\n    pass\n\ndef unused():\n    pass\n\nused()\n' > "$project/m.py"
set +e
"$bin/condor" "$project"
code=$?
set -e
[ "$code" = 3 ] || { echo "expected exit 3, got $code"; exit 1; }
