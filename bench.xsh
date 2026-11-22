#!/usr/bin/env xonsh
from pathlib import Path

$RAISE_SUBPROC_ERROR = True
cd @(Path(__file__).resolve().parent)

bash bench.sh setup
bash bench.sh verify
bash bench.sh size
sync-run --force 'true'
xonsh power/measure.xsh
