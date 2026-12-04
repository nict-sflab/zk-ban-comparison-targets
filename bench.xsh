#!/usr/bin/env xonsh
import argparse
import sys
from pathlib import Path

$XONSH_SUBPROC_CMD_RAISE_ERROR = True

parser = argparse.ArgumentParser()
parser.add_argument('--skip-alpaca-sync', action='store_true', help='skip ALPACA sync measurements')
parser.add_argument('--skip-snarkblock-tiktok-auth', action='store_true', help='skip SNARKBlock TikTok auth measurements')
parser.parse_args()
measurement_args = sys.argv[1:]

cd @(Path(__file__).resolve().parent)

bash bench.sh setup
xonsh latency/measure.xsh @(measurement_args)
bash bench.sh size
sync-run --force --yes 'true'
xonsh power/measure.xsh @(measurement_args)

$BENCH_CASE = 'tiktok'
source-bash bench.env
$REVOKE_PER_DAY = $TIKTOK_REVOKE_PER_DAY
$BENCH_DATA_DIR = 'bench-data/tiktok'
bash bench.sh setup
xonsh latency/measure.xsh --stage verify @(measurement_args)
xonsh latency/measure.xsh --stage auth --allow-failure @(measurement_args)
