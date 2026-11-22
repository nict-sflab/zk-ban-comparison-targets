#!/usr/bin/env xonsh
import argparse
import csv
import os
import re
import sys
from datetime import datetime, timedelta, timezone
from pathlib import Path

root = Path(__file__).resolve().parent
sys.path.insert(0, str(root.parent.parent / 'joulock-holmes'))
from joulock_holmes import analyze, measure

def summarize(output, row):
    output = Path(output)
    marker = re.search(r'iterations=1 trials=(\d+)\b', (output / 'benchmark.log').read_text())
    trials = int(marker[1]) if marker else 1
    if trials < 1:
        raise ValueError('trials must be positive')
    summary = {
        'trials': trials,
        'latency_s': float(row['duration_s']) / trials,
        'energy_mj_per_trial': float(row['energy_mj']) / trials,
        'avg_power_mw': float(row['avg_power_mw']),
    }
    with (output / 'summary.csv').open('w', newline='') as file:
        writer = csv.DictWriter(file, fieldnames=summary)
        writer.writeheader()
        writer.writerow(summary)
    print(f'summary: {output / "summary.csv"}')
    print(summary)


parser = argparse.ArgumentParser()
parser.add_argument('target', nargs='?', default='all', choices=['all', 'classic', 'classical', 'snarkblock', 'alpaca'])
parser.add_argument('--stage', default='all', choices=['all', 'sync', 'auth'])
parser.add_argument('--syncs', type=int, default=int(os.environ.get('ALPACA_BLOCKLIST_SIZE', '9408')), help='ALPACA block count (default: %(default)s)')
parser.add_argument('--trials', type=int, default=int(os.environ.get('BENCH_TRIALS', '1')), help='trials per measurement (default: %(default)s)')
parser.add_argument('--analyze', type=Path, help='reanalyze a saved measurement directory')
parser.add_argument('--serial', help='ADB device serial')
args = parser.parse_args()
if args.analyze:
    summarize(args.analyze, analyze(args.analyze))
    parser.exit()
if args.syncs < 1 or args.trials < 1:
    parser.error('--syncs and --trials must be positive')
cd @(root.parent)
stamp = datetime.now(timezone(timedelta(hours=9))).strftime('%Y%m%d-%H%M%S-%f')
targets = ['classic', 'snarkblock', 'alpaca'] if args.target == 'all' else [args.target.replace('classical', 'classic')]
stages = ['sync', 'auth'] if args.stage == 'all' else [args.stage]
for target in targets:
    for stage in stages:
        output = root / 'results' / f'{stamp}-{target}-{stage}'
        command = f'BENCH_TRIALS={args.trials} bash bench.sh {stage} {target}'
        if target == 'snarkblock':
            for name in ['SNARKBLOCK_CHUNK_SIZE', 'SNARKBLOCK_NUM_CHUNKS', 'SNARKBLOCK_HEAD_CHUNK_SIZE', 'SNARKBLOCK_ENTRIES']:
                if name in os.environ:
                    command = f'{name}={int(os.environ[name])} ' + command
        if target == 'alpaca':
            command = f'ALPACA_BLOCKLIST_SIZE={args.syncs} ' + command
        print(f'{target} {stage} results: {output}', flush=True)
        row = measure(output, command, serial=args.serial)
        print(output.joinpath('benchmark.log').read_text(), end='')
        summarize(output, row)
