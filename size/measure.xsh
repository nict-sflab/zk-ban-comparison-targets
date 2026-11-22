#!/usr/bin/env xonsh
import csv
import sys
import zlib
from pathlib import Path

root = Path(__file__).resolve().parent.parent
targets = sys.argv[1:] or ['classic', 'snarkblock', 'alpaca']
for target in targets:
    directory = root / 'bench-data' / target
    files = sorted(p for p in directory.iterdir() if p.is_file() and p.name != 'signature.bin'
                   and (p.suffix in ['.pk', '.vk', '.r1cs', '.bin'] or p.name.isupper()))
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
