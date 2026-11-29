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
parser.add_argument(
    'target',
    nargs='?',
    default='all',
    choices=['all', 'classic', 'classical', 'snarkblock', 'alpaca'],
)
parser.add_argument(
    '--stage',
    default='all',
    choices=['all', 'sync', 'auth', 'verify'],
)
parser.add_argument(
    '--syncs',
    type=int,
    default=int($REVOKE_PER_DAY),
    help='revocations per day (default: %(default)s)',
)
parser.add_argument(
    '--trials',
    type=int,
    default=int(os.environ.get('BENCH_TRIALS', '1')),
    help='trials per measurement (default: %(default)s)',
)
args = parser.parse_args()
if args.syncs < 1 or args.trials < 1:
    parser.error('--syncs and --trials must be positive')

cd @(root.parent)
$BENCH_TRIALS = str(args.trials)
$REVOKE_PER_DAY = str(args.syncs)
stamp = datetime.now(timezone(timedelta(hours=9))).strftime('%Y%m%d-%H%M%S-%f')

if args.target == 'all':
    targets = $BENCH_TARGETS.split()
else:
    targets = [args.target.replace('classical', 'classic')]

if args.stage == 'all':
    stages = ['sync', 'auth', 'verify']
else:
    stages = [args.stage]

data_dir = root.parent / $BENCH_DATA_DIR
remote_data_dir = os.path.relpath(data_dir, root.parent)
scenario = $BENCH_CASE

for target in targets:
    for stage in stages:
        output = root / 'results' / f'{stamp}-{scenario}-{target}-{stage}'
        output.mkdir(parents=True)
        print(f'{target} {stage} results: {output}', flush=True)

        if stage in ['sync', 'auth']:
            command = [
                'env',
                f'BENCH_CASE={scenario}',
                f'BENCH_DATA_DIR={remote_data_dir}',
                f'REVOKE_PER_DAY={args.syncs}',
                f'BENCH_TRIALS={args.trials}',
            ]
            if target == 'snarkblock':
                chunk_options = [
                    'SNARKBLOCK_CHUNK_SIZE',
                    'SNARKBLOCK_NUM_CHUNKS',
                    'SNARKBLOCK_HEAD_CHUNK_SIZE',
                    'SNARKBLOCK_ENTRIES',
                ]
                for name in chunk_options:
                    if name in os.environ:
                        command.append(f'{name}={os.environ[name]}')

            command.extend(['bash', 'bench.sh', stage, target])
            sync-run --force --yes @(command)
        else:
            bash bench.sh @(stage) @(target)

        log_path = data_dir / target / f'{stage}.log'
        log = log_path.read_text()
        (output / 'benchmark.log').write_text(log)

        markers = re.findall(r'\biterations=1 trials=(\d+) latency_s=([0-9.]+)\b', log)
        if len(markers) != 1:
            raise ValueError('Expected exactly one latency measurement marker')
        trials, latency = markers[0]

        summary = {
            'case': scenario,
            'revocations_per_day': args.syncs,
            'trials': int(trials),
            'latency_s': float(latency),
        }
        summary_path = output / 'summary.csv'
        with summary_path.open('w', newline='') as file:
            writer = csv.DictWriter(file, fieldnames=summary)
            writer.writeheader()
            writer.writerow(summary)
        print(f'summary: {summary_path}')
        print(summary)
