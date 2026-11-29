#!/usr/bin/env xonsh
import argparse
import csv
import os
import re
from datetime import datetime, timedelta, timezone
from pathlib import Path

$XONSH_SUBPROC_CMD_RAISE_ERROR = True

root = Path(__file__).resolve().parent
source-bash @(root.parent / 'bench.env')

parser = argparse.ArgumentParser()
parser.add_argument('target', nargs='?', default='all', choices=['all', 'classic', 'classical', 'snarkblock', 'alpaca'])
parser.add_argument('--stage', default='all', choices=['all', 'sync', 'auth'])
parser.add_argument('--syncs', type=int, default=int($REVOKE_PER_DAY), help='revocations per day (default: %(default)s)')
parser.add_argument('--trials', type=int, default=int(os.environ.get('BENCH_TRIALS', '1')), help='trials per measurement (default: %(default)s)')
args = parser.parse_args()
if args.syncs < 1 or args.trials < 1:
    parser.error('--syncs and --trials must be positive')

cd @(root.parent)
$BENCH_TRIALS = str(args.trials)
$REVOKE_PER_DAY = str(args.syncs)
stamp = datetime.now(timezone(timedelta(hours=9))).strftime('%Y%m%d-%H%M%S-%f')
targets = ['classic', 'snarkblock', 'alpaca'] if args.target == 'all' else [args.target.replace('classical', 'classic')]
stages = ['sync', 'auth'] if args.stage == 'all' else [args.stage]
for target in targets:
    for stage in stages:
        output = root / 'results' / f'{stamp}-{target}-{stage}'
        output.mkdir(parents=True)
        print(f'{target} {stage} results: {output}', flush=True)
        bash bench.sh @(stage) @(target)
        log = (root.parent / 'bench-data' / target / f'{stage}.log').read_text()
        (output / 'benchmark.log').write_text(log)
        markers = re.findall(r'\biterations=1 trials=(\d+) latency_s=([0-9.]+)\b', log)
        if len(markers) != 1:
            raise ValueError('Expected exactly one latency measurement marker')
        trials, latency = markers[0]
        summary = {'trials': int(trials), 'latency_s': float(latency)}
        with (output / 'summary.csv').open('w', newline='') as file:
            writer = csv.DictWriter(file, fieldnames=summary)
            writer.writeheader()
            writer.writerow(summary)
        print(f'summary: {output / "summary.csv"}')
        print(summary)
