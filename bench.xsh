#!/usr/bin/env xonsh
from pathlib import Path

$XONSH_SUBPROC_CMD_RAISE_ERROR = True
cd @(Path(__file__).resolve().parent)

bash bench.sh setup
xonsh latency/measure.xsh
bash bench.sh size
sync-run --force --yes 'true'
xonsh power/measure.xsh
