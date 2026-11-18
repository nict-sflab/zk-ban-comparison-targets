#!/usr/bin/env xonsh
import csv
import io
import re
from datetime import datetime, timedelta, timezone
from pathlib import Path

$XONSH_SUBPROC_CMD_RAISE_ERROR = True
root = Path(__file__).resolve().parent
stamp = datetime.now(timezone(timedelta(hours=9))).strftime('%Y%m%d-%H%M%S')
output = root / 'results' / stamp
output.mkdir(parents=True)
print(f'results: {output}', flush=True)

ssh = ['ssh', '-F', '/dev/null', '-p', '8022', '-o', 'BatchMode=yes',
       '-o', 'ConnectTimeout=10', '-o', 'ServerAliveInterval=30', 'u0_a20@10.178.130.6']
adb_boot = $(adb shell cat /proc/sys/kernel/random/boot_id).strip()
ssh_boot = $(@(ssh) 'cat /proc/sys/kernel/random/boot_id').strip()
assert adb_boot == ssh_boot, 'SSH and ADB must connect to the same device'
output.joinpath('device.txt').write_text($(adb shell getprop ro.build.fingerprint))

session = f'zkban-{stamp}'
remote_trace = f'/data/misc/perfetto-traces/{session}.perfetto-trace'
adb shell perfetto --txt -c - @(f'--detach={session}') -o @(remote_trace) < @(str(root / 'wattson.cfg'))
try:
    print('Running Prove on Termux; preparation can take several minutes.', flush=True)
    command = """set -e
cd ~/zk-ban-comparison-targets/abration
termux-wake-lock
trap termux-wake-unlock EXIT
go test ./bench -run '^$' -bench '^BenchmarkNonRevocation/Prove$' -benchtime 1x -timeout 0
"""
    ![@(ssh) @(command) > @(str(output / 'benchmark.log')) 2>&1]
finally:
    adb shell perfetto @(f'--attach={session}') --stop
    adb pull @(remote_trace) @(str(output / 'trace.perfetto-trace'))

log = output.joinpath('benchmark.log').read_text()
match, = re.findall(r'pid=(\d+) clock=CLOCK_BOOTTIME start_ns=(\d+) end_ns=(\d+) iterations=(\d+)', log)
pid, start, end, iterations = map(int, match)
assert iterations == 1 and end > start
sql = f"""
INCLUDE PERFETTO MODULE wattson.aggregation;
CREATE PERFETTO TABLE sync_window AS
WITH clock AS (
  SELECT ts - clock_value AS offset_ns FROM clock_snapshot
  WHERE clock_id = 6 LIMIT 1
)
SELECT 0 AS period_id, {start} + offset_ns AS ts, {end - start} AS dur FROM clock;

SELECT w.dur / 1e9 AS duration_s,
       SUM(a.total_mws) AS energy_mj,
       SUM(a.total_mws) * 1e9 / w.dur AS avg_power_mw,
       w.ts >= trace_start() AND w.ts + w.dur <= trace_end() AS complete_window,
       (SELECT COALESCE(SUM(value), 0) FROM stats WHERE severity = 'data_loss') AS data_loss_events
FROM sync_window w
LEFT JOIN wattson_threads_aggregation!(sync_window) a
  ON a.period_id = w.period_id AND a.pid = {pid}
GROUP BY w.period_id, w.ts, w.dur;
"""
output.joinpath('query.sql').write_text(sql)
result = $(trace_processor_shell -q @(str(output / 'query.sql')) @(str(output / 'trace.perfetto-trace')))
output.joinpath('result.csv').write_text(result)
row, = list(csv.DictReader(io.StringIO(result)))
assert row['complete_window'] == '1' and row['data_loss_events'] == '0', 'Trace is incomplete or lost events'
avg_power = float(row['avg_power_mw'])
print(log, end='')
print(f'avg_power_mw={avg_power}')
print(f'energy_mj={row["energy_mj"]}, duration_s={row["duration_s"]}')
