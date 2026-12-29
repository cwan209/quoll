#!/bin/sh
# The black-box suite: starts Redis, runs every case against it, takes it down.
set -eu
cd "$(dirname "$0")/.."
C="docker compose -p bbtest-v1 -f infra/docker-compose.yml"
$C up -d
trap '$C down -v' EXIT
export PARCEL_DB=bbtest-v1-db
echo "filling the tariff tables..."
sleep "${BB_FILL_SECONDS:-80}"
python3 -m unittest discover -v -s bbtest -p 'case_*.py'
