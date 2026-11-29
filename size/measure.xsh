#!/usr/bin/env xonsh
import csv
import os
import sys
import zlib
from pathlib import Path

root = Path(__file__).resolve().parent.parent
targets = sys.argv[1:] or ['classic', 'snarkblock', 'alpaca']
for target in targets:
    directory = root / os.environ.get('BENCH_DATA_DIR', 'bench-data') / target
    files = sorted(p for p in directory.iterdir() if p.is_file() and p.name != 'signature.bin'
                   and (p.suffix in ['.pk', '.vk', '.r1cs', '.bin'] or p.name.isupper()))
    if target == 'snarkblock':
        chunks = [os.environ.get('SNARKBLOCK_CHUNK_SIZE', '90'), os.environ.get('SNARKBLOCK_HEAD_CHUNK_SIZE', '731')]
        files = [p for p in files if not p.name.startswith('chunk-') or p.stem[6:] in chunks]
    rows = [['storage', p.name, p.stat().st_size] for p in files]
    rows.append(['storage', 'total', sum(row[2] for row in rows)])
    signature = (directory / 'signature.bin').read_bytes()
    rows += [['signature', 'binary', len(signature)],
             ['signature', 'zlib', len(zlib.compress(signature))]]
    output = directory / 'sizes.csv'
    with output.open('w', newline='') as file:
        writer = csv.writer(file)
        writer.writerow(['kind', 'name', 'bytes'])
        writer.writerows(rows)
    print(f'{target} sizes: {output}')
    print(output.read_text(), end='')
