#!/usr/bin/env xonsh
from pathlib import Path

$XONSH_SUBPROC_CMD_RAISE_ERROR = True
cd @(Path(__file__).resolve().parent)

bash bench.sh setup
bash bench.sh verify
bash bench.sh size
xonsh latency/measure.xsh
sync-run --force --yes 'true'
xonsh power/measure.xsh
