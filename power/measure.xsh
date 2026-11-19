#!/usr/bin/env xonsh
import argparse
import sys
from datetime import datetime, timedelta, timezone
from pathlib import Path

root = Path(__file__).resolve().parent
sys.path.insert(0, str(root.parent.parent / 'joulock-holmes'))
from joulock_holmes import analyze, measure

parser = argparse.ArgumentParser()
parser.add_argument('target', nargs='?', default='classical', choices=['classical', 'snarkblock', 'alpaca'])
parser.add_argument('--syncs', type=int, default=10, help='ALPACA sync steps, including the initial block (default: 10)')
parser.add_argument('--analyze', type=Path, help='reanalyze a saved measurement directory')
parser.add_argument('--serial', help='ADB device serial')
args = parser.parse_args()
if args.analyze:
    print(analyze(args.analyze))
    parser.exit()
if args.syncs < 1:
    parser.error('--syncs must be positive')
stamp = datetime.now(timezone(timedelta(hours=9))).strftime('%Y%m%d-%H%M%S')
output = root / 'results' / f'{stamp}-{args.target}'
print(f'results: {output}', flush=True)
print(f'Running {args.target} sync on Termux; preparation can take several minutes.', flush=True)

command = {
    'classical': "cd ../abration\ngo test ./bench -run '^$' -bench '^BenchmarkNonRevocation/Prove$' -benchtime 1x -timeout 0",
    'snarkblock': 'cd ../snarkblock\ncargo run --offline --release --example sync_power',
    'alpaca': f'cd ../alpaca/alpaca\nRSMT2_CVC4_CMD=cvc5 cargo run --offline --release --example sync_power -- {args.syncs}',
}[args.target]

row = measure(output, command, serial=args.serial)
print(output.joinpath('benchmark.log').read_text(), end='')
print(f'avg_power_mw={row["avg_power_mw"]}')
print(f'energy_mj={row["energy_mj"]}, duration_s={row["duration_s"]}')
