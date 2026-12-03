#!/usr/bin/env xonsh
import argparse
import csv
import json
import os
import re
import shutil
import subprocess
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
    default=int(os.environ.get('BENCH_TRIALS', '5')),
    help='trials per measurement (default: %(default)s)',
)
parser.add_argument('--allow-failure', action='store_true', help='save failed measurements and continue')
parser.add_argument('--skip-alpaca-sync', action='store_true', help='skip ALPACA sync measurements')
parser.add_argument('--skip-snarkblock-tiktok-auth', action='store_true', help='skip SNARKBlock TikTok auth measurements')
args = parser.parse_args()
if args.syncs < 1 or args.trials < 1:
    parser.error('--syncs and --trials must be positive')

cd @(root.parent)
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
        if (args.skip_alpaca_sync and target == 'alpaca' and stage == 'sync') or (
            args.skip_snarkblock_tiktok_auth and target == 'snarkblock' and scenario == 'tiktok' and stage == 'auth'
        ):
            print(f'{scenario} {target} {stage}: skipped', flush=True)
            continue
        trials = 1 if target == 'snarkblock' and scenario == 'tiktok' and stage == 'auth' else args.trials
        $BENCH_TRIALS = str(trials)
        output = root / 'results' / f'{stamp}-{scenario}-{target}-{stage}'
        output.mkdir(parents=True)
        print(f'{target} {stage} results: {output}', flush=True)
        log_path = data_dir / target / f'{stage}.log'
        log_path.unlink(missing_ok=True)
        memory_dir = data_dir / target / f'{stamp}-{stage}-memory'

        if stage in ['sync', 'auth']:
            command = [
                'env',
                f'BENCH_CASE={scenario}',
                f'BENCH_DATA_DIR={remote_data_dir}',
                f'REVOKE_PER_DAY={args.syncs}',
                f'BENCH_TRIALS={trials}',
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

            if scenario == 'tiktok':
                command.extend(['python3', 'latency/memory.py', os.path.relpath(memory_dir, root.parent)])
            command.extend(['bash', 'bench.sh', stage, target])
            command = ['sync-run', '--force', '--yes', *command]
        else:
            command = ['bash', 'bench.sh', stage, target]

        with (output / 'runner.log').open('w') as runner_log:
            process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                       text=True, env=__xonsh__.env.detype())
            for line in process.stdout:
                print(line, end='', flush=True)
                runner_log.write(line)
                runner_log.flush()
            exit_code = process.wait()

        log = log_path.read_text() if log_path.is_file() else ''
        (output / 'benchmark.log').write_text(log)
        memory = {}
        if memory_dir.is_dir():
            shutil.copytree(memory_dir, output / 'memory')
            if (memory_dir / 'summary.json').is_file():
                memory = json.loads((memory_dir / 'summary.json').read_text())

        markers = re.findall(r'\biterations=1 trials=(\d+) latency_s=([0-9.]+)\b', log)
        status = 'failed' if exit_code else 'ok' if len(markers) == 1 else 'invalid_measurement'
        trials, latency = markers[0] if status == 'ok' else (trials, None)

        summary = {
            'case': scenario,
            'revocations_per_day': args.syncs,
            'trials': int(trials),
            'latency_s': float(latency) if latency is not None else '',
            'status': status,
            'exit_code': exit_code,
        }
        if scenario == 'tiktok':
            summary['max_rss_kb'] = memory.get('max_rss_kb')
            summary['oom_kill_delta'] = memory.get('oom_kill_delta')
        summary_path = output / 'summary.csv'
        with summary_path.open('w', newline='') as file:
            writer = csv.DictWriter(file, fieldnames=summary)
            writer.writeheader()
            writer.writerow(summary)
        print(f'summary: {summary_path}')
        print(summary)
        if status != 'ok' and not args.allow_failure:
            raise RuntimeError(f'{target} {stage}: {status}; see {output}')
