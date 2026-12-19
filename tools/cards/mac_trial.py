"""在隔离构建目录中制作、挂载和核验 Apple Silicon 试验包。"""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
APP = ROOT / 'apps/desktop'
CONFIG = json.loads((APP / 'src-tauri/tauri.conf.json').read_text())
TARGET = 'aarch64-apple-darwin'
BRIDGE = 'fox-stars-lab-mcp-server.mjs'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def manifest(root):
    return {str(p.relative_to(root)): digest(p) for p in root.rglob('*') if p.is_file()}


def inspect(app):
    subprocess.run(['codesign', '--verify', '--deep', '--strict', app], check=True)
    data = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    assert data['LSMinimumSystemVersion'].startswith('14.')
    assert data['CFBundleShortVersionString'] == CONFIG['version']
    assert data['CFBundleIdentifier'] == 'com.foxwork.fox-stars-lab.verify'
    exe = app / 'Contents/MacOS' / data['CFBundleExecutable']
    subprocess.run(['lipo', '-verify_arch', 'arm64', exe], check=True)
    resources = app / 'Contents/Resources'
    for file in [ROOT / 'LICENSE', ROOT / 'tools/mcp' / BRIDGE, ROOT / 'docs/release/mac-trial-checklist.md']:
        assert digest(resources / file.name) == digest(file)
    assert sum(line.startswith('Required Notice:') for line in (resources / 'LICENSE').read_text().splitlines()) == 2
    for p in app.rglob('*'):
        if p.is_file():
            assert not p.is_symlink() and p.suffix not in {'.sqlite3', '.db', '.env'}
            assert str(Path.home()).encode() not in p.read_bytes(), '安装包内含构建用户路径'
    return manifest(app)


def build():
    (ROOT / 'target/verification').mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(dir=ROOT / 'target/verification', prefix='trial-mac-'))
    print(out, flush=True)
    work = tempfile.TemporaryDirectory(prefix='fsl-arm-')
    target = Path(work.name).resolve()
    # 宿主过程宏由构建机加载，只有显式目标产物需要设置最低系统版本。
    wrapper = target / 'host-rustc'
    wrapper.write_text("""#!/bin/sh
case " $* " in
  *" --target aarch64-apple-darwin "*) ;;
  *) unset MACOSX_DEPLOYMENT_TARGET ;;
esac
exec "$@"
""")
    wrapper.chmod(0o700)
    env = dict(os.environ, RUSTC_WRAPPER=str(wrapper), CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE='true',
               MACOSX_DEPLOYMENT_TARGET='14.0', COREPACK_ENABLE_NETWORK='0', CI='true',
               RUSTFLAGS=f'--remap-path-prefix={Path.home()}=/build --remap-path-prefix={target}=/target')
    if not env.get('ORT_LIB_PATH'):
        paths = {p.parent for p in (Path.home() / 'Library/Caches/ort.pyke.io/dfbin' / TARGET).rglob('libonnxruntime.a')}
        if len(paths) != 1:
            raise SystemExit('请先准备对应的 ONNX 运行库并设置 ORT_LIB_PATH')
        env['ORT_LIB_PATH'] = str(paths.pop())
    # Cargo 的依赖脚本另取原生库。复用经 prepare-native-runtime 校验过的离线输入。
    runtime = APP / 'src-tauri/runtime/libzvec_c_api.dylib'
    subprocess.run(['node','scripts/prepare-native-runtime.mjs','--bootstrap','--target',TARGET], cwd=APP, check=True)
    import tarfile
    (out/'TARGET').write_text(TARGET)
    archive = out/'zvec.tar.gz'
    with tarfile.open(archive,'w:gz') as tar:
        tar.add(runtime, arcname=runtime.name)
        tar.add(out/'TARGET',arcname='TARGET')
    env.update(ZVEC_PREBUILT_URL=archive.as_uri())
    config = json.dumps({'identifier': 'com.foxwork.fox-stars-lab.verify'})
    subprocess.run(['pnpm', 'exec', 'tauri', 'build', '--ci', '--target', TARGET, '--bundles', 'app',
                    '--config', config], cwd=APP, env=env, check=True)
    app, = (target / TARGET / 'release/bundle/macos').glob('*.app')
    stage = out / 'volume'
    stage.mkdir()
    shutil.copytree(app, stage / app.name, symlinks=True)
    (stage/'Applications').symlink_to('/Applications')
    shutil.copy(ROOT/'docs/release/mac-trial-checklist.md', stage)
    shutil.copy(ROOT/'LICENSE', stage)
    baseline = inspect(app)
    name = CONFIG['productName'].replace(' ', '-') + '_' + CONFIG['version'] + '_aarch64.dmg'
    disk = out / name
    subprocess.run(['hdiutil','create','-volname',CONFIG['productName'],'-srcfolder',stage,
                    '-fs','HFS+','-format','UDZO',disk], check=True)
    mount = out/'mount'
    subprocess.run(['hdiutil','attach','-readonly','-nobrowse','-mountpoint',mount,disk],check=True)
    try:
        assert inspect(mount/app.name) == baseline
        assert digest(mount/'LICENSE') == digest(ROOT/'LICENSE')
        assert digest(mount/'mac-trial-checklist.md') == digest(ROOT/'docs/release/mac-trial-checklist.md')
        shutil.copytree(mount/app.name, out/app.name, symlinks=True)
    finally:
        subprocess.run(['hdiutil','detach',mount],check=True)
    assert inspect(out/app.name) == baseline
    (out/'manifest.json').write_text(json.dumps(baseline,indent=2))
    (out/'SHA256SUMS').write_text(f'{digest(disk)}  {name}\n')
    archive.unlink()
    (out/'TARGET').unlink()
    shutil.rmtree(stage)
    work.cleanup()
    print(digest(disk), name)


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit('请启用 Python 断言')
    build()
