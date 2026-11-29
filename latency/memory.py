#!/usr/bin/env python3
import csv
import json
import re
import resource
import subprocess
import sys
import time
from pathlib import Path

output = Path(sys.argv[1])
output.mkdir(parents=True)


def snapshot(label=None):
    values = {}
    for name in ['meminfo', 'vmstat']:
        try:
            contents = Path('/proc', name).read_text()
        except OSError as error:
            contents = f'{error}\n'
        if label:
            (output / f'{name}-{label}.txt').write_text(contents)
        values.update({key: int(value) for key, value in re.findall(
            r'^(MemAvailable|SwapFree|oom_kill):?\s+(\d+)', contents, re.MULTILINE,
        )})
    return values


summary_path = output / 'summary.json'
summary_path.write_text(json.dumps({'exit_code': None, 'max_rss_kb': None, 'oom_kill_delta': None}) + '\n')
before = snapshot('before')
start = time.monotonic()
process = subprocess.Popen(sys.argv[2:])
with (output / 'memory.csv').open('w', newline='', buffering=1) as file:
    writer = csv.writer(file)
    writer.writerow(['elapsed_s', 'mem_available_kb', 'swap_free_kb', 'oom_kill'])
    while True:
        values = snapshot()
        writer.writerow([time.monotonic() - start, values.get('MemAvailable'),
                         values.get('SwapFree'), values.get('oom_kill')])
        file.flush()
        try:
            exit_code = process.wait(timeout=1)
            break
        except subprocess.TimeoutExpired:
            pass
after = snapshot('after')
summary = {
    'exit_code': exit_code,
    'max_rss_kb': resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
    'oom_kill_delta': after['oom_kill'] - before['oom_kill']
        if 'oom_kill' in before and 'oom_kill' in after else None,
}
(output / 'summary.tmp').write_text(json.dumps(summary, indent=2) + '\n')
(output / 'summary.tmp').replace(summary_path)
print(f'memory: {json.dumps(summary)}', flush=True)
sys.exit(exit_code if exit_code >= 0 else 128 - exit_code)
