"""B017。在仓库根目录运行，用同一构建做 136、独立浏览器及临时 SQLite 对照。"""
import collections
import json
import math
import os
from pathlib import Path
import re
import statistics
import subprocess as sp
import tempfile

SIZES = (0, 100, 1000, 10000)
TAURI = Path('apps/desktop/src-tauri')


def sqlite_samples(out):
    command = ['cargo','test','--locked','--offline','--manifest-path',str(TAURI/'Cargo.toml'),
               '--example','perf_baseline','--no-run','--message-format=json']
    with (out/'build-rust.log').open('w') as log:
        result = sp.run(command, text=True, stdout=sp.PIPE, stderr=log)
        streams = [json.loads(line) for line in result.stdout.splitlines() if line.startswith('{')]
        log.writelines(str(i.get("message",{}).get("rendered","")) for i in streams)
    result.check_returncode()
    exe = next(v['executable'] for v in streams if v.get("executable")
               and v.get('target',{}).get('name') == 'perf_baseline')
    runtime = (TAURI/'runtime').resolve()
    samples = []
    for size in SIZES:
        for i in range(5):
            with tempfile.TemporaryDirectory(prefix="fsl-b017-") as d:
                result = sp.run(['/usr/bin/time','-l','/usr/bin/env','DYLD_LIBRARY_PATH='+str(runtime),
                                 exe,'--exact','perf_baseline','--nocapture'], text=True,
                                env=dict(os.environ, FSL_SCALE=str(size), FSL_ROUND=str(i),
                                         FSL_PERF_TMP=d), capture_output=True)
                if result.returncode:
                    (out/'failure.log').write_text(result.stdout+result.stderr)
                    result.check_returncode()
                data = json.loads(next(x[5:] for x in result.stdout.splitlines() if x.startswith('PERF ')))
                peak = int(re.search(r'(\d+)\s+maximum resident set size',result.stderr)[1])
                samples.append(dict(size=size,coldStart=i,peakRss=peak,reads=data))
                (out/'sqlite.json').write_text(json.dumps(samples,indent=1))
        print('SQLite', size, flush=True)


def stats(folder):
    """调用是页面 IPC 或 Rust 视图函数次数，行数是返回行，不推算 SQLite 物理读。"""
    web = json.loads((folder/'web.json').read_text())
    db = json.loads((folder/'sqlite.json').read_text())
    report = {'browser': web['browser'], 'web': {}, 'sqlite': {}}
    for size in SIZES:
        group, = [g for g in web['samples'] if g['size'] == size]
        pages = group['cold'] + group['hot']
        processes = [s for s in db if s['size'] == size]
        for layer, rows, peak, last in [
            ('web', pages, max(r['heap'] for r in pages), 'sync'),
            ('sqlite', [r for s in processes for r in s['reads']], max(s['peakRss'] for s in processes), 'refresh')
        ]:
            expected = dict(cold=5,search=30,**{last:30})
            if size:
                expected['next'] = 30
            if collections.Counter(r['kind'] for r in rows) != expected:
                raise ValueError(f'{layer} {size} 样本不完整')
            data = {'peakBytes': peak}
            report[layer][size] = data
            for kind, count in expected.items():
                selected = [r for r in rows if r['kind']==kind]
                ms = sorted(r['ms'] for r in selected)
                fields = ['ipc','legacyCalls','legacyRows','pageCalls','pageRows'] if layer=='web' else ['rows']
                bounds = {k: [min(r[k] for r in selected), max(r[k] for r in selected)] for k in fields}
                data[kind] = dict(n=count, p50=round(statistics.median(ms),1),
                                  p95=round(ms[math.ceil(count*.95)-1],1), **bounds)
    return report


def main():
    parent = Path('target/verification').resolve()
    parent.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(dir=parent, prefix='perf-'))
    print(out, flush=True)
    env = dict(os.environ)
    env.setdefault('FSL_BROWSER_CHANNEL','chrome')
    env.setdefault('FSL_PLAYWRIGHT_PATH',str(Path('target/ui-deps/node_modules/playwright').resolve()))
    with (out/'env.txt').open('w') as log:
        for cmd in ['git show -s --format=%H,%T HEAD','sw_vers','uname -m','sysctl -n hw.memsize',
                    'sysctl -n machdep.cpu.brand_string','node -v','pnpm -v','rustc -V']:
            sp.run(cmd.split(), stdout=log, check=True)
    with (out/'build-web.log').open('w') as log:
        sp.run(['tools/cards/run.sh','web-build'],stdout=log,stderr=sp.STDOUT,check=True)
    with (out/'136.log').open('w') as log:
        sp.run(['tools/cards/run.sh','ui-test','--sync-reads'],stdout=log,stderr=sp.STDOUT,check=True,
               env=dict(env,FSL_ACCEPTANCE_OUT=str(out/'136')))
    sp.run(['node','tools/dev-ui/perf-web.mjs',out/'web.json'],env=env,check=True)
    sqlite_samples(out)
    report = stats(out)
    if any(row[key][1] for data in report['web'].values() for k,row in data.items()
           if k!='peakBytes' for key in ['legacyCalls','legacyRows']):
        raise ValueError('出现旧列表读取')
    (out/'summary.json').write_text(json.dumps(report,indent=2))


if __name__ == '__main__':
    main()
