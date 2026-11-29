#!/usr/bin/env xonsh
from pathlib import Path

$XONSH_SUBPROC_CMD_RAISE_ERROR = True
cd @(Path(__file__).resolve().parent)

bash bench.sh setup
xonsh latency/measure.xsh
bash bench.sh size
sync-run --force --yes 'true'
xonsh power/measure.xsh

$BENCH_CASE = 'tiktok'
source-bash bench.env
$REVOKE_PER_DAY = $TIKTOK_REVOKE_PER_DAY
$BENCH_DATA_DIR = 'bench-data/tiktok'
bash bench.sh setup
xonsh latency/measure.xsh --stage verify
xonsh latency/measure.xsh --stage auth --allow-failure
