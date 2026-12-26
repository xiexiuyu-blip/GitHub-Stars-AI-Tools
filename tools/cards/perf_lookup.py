"""在全新进程中测合成万项库，每个查询分别记录初次和后续耗时。"""
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile

from perf import TAURI


def measure(test, groups):
    command = ['cargo', 'test', '--locked', '--offline', '--manifest-path', str(TAURI / 'Cargo.toml'),
               '--example', 'perf_baseline', '--no-run', '--message-format=json']
    build = subprocess.run(command, stdout=subprocess.PIPE, text=True, check=True)
    exe, = [m['executable'] for m in map(json.loads, build.stdout.splitlines())
            if m.get('executable') and m.get('target', {}).get('name') == 'perf_baseline']
    samples = {}
    for index in range(5):
        with tempfile.TemporaryDirectory(prefix='lookup-') as root:
            env = dict(os.environ, FSL_PERF_TMP=root, DYLD_LIBRARY_PATH=str((TAURI/'runtime').resolve()))
            run = subprocess.run([exe, '--exact', test, '--nocapture'], env=env, text=True,
                                 stdout=subprocess.PIPE, check=True)
            for line in run.stdout.splitlines():
                if line.startswith('LOOKUP '):
                    record = json.loads(line[7:])
                    key = (record['query'], record['entry'], 'hot' if record['round'] else 'first')
                    samples.setdefault(key, []).append(record)
    assert len(samples) == groups
    report = []
    for (query, entry, kind), rows in samples.items():
        ms = sorted(round(row['ms'], 2) for row in rows)
        assert len(ms) == (5 if kind == 'first' else 15)
        hits, = {r['hits'] for r in rows}
        report.append(dict(query=query, entry=entry, kind=kind, hits=hits, ms=ms,
                           median=statistics.median(ms), p95=ms[math.ceil(len(ms)*.95)-1]))

    if any(row['hits'] == 0 for row in report):
        raise ValueError('三入口应命中固定查询，请核对样本和召回策略')
    return report


if __name__ == '__main__':
    print(json.dumps(measure("perf_lookup",18), indent=2, ensure_ascii=False))
