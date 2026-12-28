"""在独立目录中制作 Apple Silicon 验证包或正式标识候选。不会安装或发布。"""
import argparse
import re
import tarfile
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile

import release_target

ROOT = Path(__file__).resolve().parents[2]
APP = ROOT / 'apps/desktop'
CONFIG = json.loads((APP / 'src-tauri/tauri.conf.json').read_text())
TARGET = 'aarch64-apple-darwin'
BRIDGE = 'fox-stars-lab-mcp-server.mjs'
BUNDLE = 'com.foxwork.fox-stars-lab'
CHECKLIST = ROOT / 'docs/release/mac-trial-checklist.md'
FILES = {'Contents/Frameworks/libzvec_c_api.dylib', 'Contents/Info.plist',
         'Contents/MacOS/gsat-desktop', 'Contents/_CodeSignature/CodeResources',
         *('Contents/Resources/'+x for x in ['LICENSE', BRIDGE, 'icon.icns', CHECKLIST.name])}


def identity(candidate):
    return BUNDLE if candidate else BUNDLE + '.verify'


def filename(candidate):
    prefix = 'Fox-Stars-Lab' if candidate else 'Fox-Stars-Lab-VERIFY'
    return f"{prefix}_{CONFIG['version']}_aarch64.dmg"


def check_config():
    version = CONFIG['version']
    assert re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version)
    assert CONFIG['identifier'] == BUNDLE and CONFIG['productName'] == 'Fox Stars Lab'
    assert CONFIG['bundle']['createUpdaterArtifacts'] is False and CONFIG['plugins']['updater']['endpoints'] == []
    assert CONFIG['bundle']['macOS']['minimumSystemVersion'] == '14.0'
    mac = json.loads((APP/'src-tauri/tauri.macos.conf.json').read_text())
    assert mac['bundle']['macOS']['signingIdentity'] == '-'
    for folder in (APP, ROOT):
        assert json.loads((folder/'package.json').read_text())['version'] == version
    assert f'version = "{version}"' in (APP/'src-tauri/Cargo.toml').read_text().split('[lib]')[0]
    assert f'name = "gsat-desktop"\nversion = "{version}"' in (APP/'src-tauri/Cargo.lock').read_text()
    return version


def check_info(data, candidate):
    assert data['CFBundleIdentifier'] == identity(candidate), '应用身份不匹配'
    assert data['CFBundleShortVersionString'] == data['CFBundleVersion'] == CONFIG['version']
    assert data['CFBundleExecutable'] == 'gsat-desktop'
    assert data['LSMinimumSystemVersion'] in ('14.0','14.0.0')


def check_files(root):
    paths = list(root.rglob('*'))
    assert not root.is_symlink() and all(not p.is_symlink() for p in paths)
    assert {p.relative_to(root).as_posix() for p in paths if not p.is_dir()} == FILES, '包内文件不符'
    for p in paths:
        if p.is_dir():
            assert any((root/f).is_relative_to(p) for f in FILES)
            continue
        assert p.is_file()
        contents = p.read_bytes()
        for marker in (str(Path.home()).encode(), str(ROOT).encode()):
            assert marker not in contents, '包内含构建用户路径'
        # 上游预编译库内含 GitHub Actions 的公开项目构建路径，限定到各自的二进制。
        project = {'gsat-desktop': b'ort-artifacts', 'libzvec_c_api.dylib': b'zvec-rust'}.get(p.name)
        if project:
            prefix = b'/Users/' + b'runner/work/' + project + b'/'
            contents = contents.replace(prefix, b'/build/')
        assert not re.search(rb'/(?:Users|home)/[\w.\x80-\xff-]',contents), '包内含用户目录'



def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def manifest(root):
    return {str(p.relative_to(root)): digest(p) for p in root.rglob('*') if p.is_file()}


def inspect(app, candidate):
    check_files(app)
    subprocess.run(['codesign','--verify','--deep','--strict',app], check=True)
    signature = subprocess.check_output(['codesign','-dv','--verbose=4',app], stderr=subprocess.STDOUT)
    assert b'Signature=adhoc' in signature
    data = plistlib.loads((app/'Contents/Info.plist').read_bytes())
    check_info(data, candidate)
    for binary in ['Contents/MacOS/gsat-desktop','Contents/Frameworks/libzvec_c_api.dylib']:
        assert subprocess.check_output(['lipo','-archs',app/binary],text=True).strip() == 'arm64'
        load = subprocess.check_output(['otool','-l',app/binary],text=True)
        assert re.search(r'\bminos 14\.0\b',load), '最低系统版本不符'
    resources = app/'Contents/Resources'
    for file in [ROOT/'LICENSE',ROOT/'tools/mcp'/BRIDGE,CHECKLIST]:
        assert digest(resources/file.name) == digest(file)
    assert sum(line.startswith('Required Notice:') for line in (resources/'LICENSE').read_text().splitlines()) == 2
    return manifest(app)


def check_bridge(app, home):
    # 只做随包 stdio 握手和工具枚举，隔离用户目录并禁止联网。
    messages = ''.join(json.dumps(dict(jsonrpc='2.0',id=i,method=m))+'\n'
                       for i,m in enumerate(['initialize','tools/list']))
    result = subprocess.run(['/usr/bin/sandbox-exec','-p','(version 1)(allow default)(deny network*)',
                             shutil.which('node'),app/'Contents/Resources'/BRIDGE],
                            input=messages, text=True, capture_output=True, check=True,
                            cwd=home, timeout=20, env=dict(HOME=str(home),CFFIXED_USER_HOME=str(home),
                                                         TMPDIR=str(home),PATH='/usr/bin:/bin'))
    replies = {r['id']:r['result'] for r in map(json.loads,result.stdout.splitlines())}
    assert replies[0]['serverInfo']['name'] == 'fox-stars-lab-mcp-readonly'
    assert [t['name'] for t in replies[1]['tools']] == ['fox_stars_health','fox_stars_search']


def compile_app(target, candidate):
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
    env = dict({k:os.environ[k] for k in ('HOME','PATH','TMPDIR','LANG','ORT_LIB_PATH','RUSTUP_HOME',
               'CARGO_HOME','DEVELOPER_DIR','SDKROOT','COREPACK_HOME') if k in os.environ}, RUSTC_WRAPPER=str(wrapper), CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE='true',
               MACOSX_DEPLOYMENT_TARGET='14.0', COREPACK_ENABLE_NETWORK='0', CI='true',
               npm_config_verify_deps_before_run='false', pnpm_config_verify_deps_before_run='false',
               RUSTFLAGS=f'--remap-path-prefix={Path.home()}=/build --remap-path-prefix={target}=/target')
    if not env.get('ORT_LIB_PATH'):
        paths = {p.parent for p in (Path.home() / 'Library/Caches/ort.pyke.io/dfbin' / TARGET).rglob('libonnxruntime.a')}
        if len(paths) != 1:
            raise SystemExit('请先准备对应的 ONNX 运行库并设置 ORT_LIB_PATH')
        env['ORT_LIB_PATH'] = str(paths.pop())
    # Cargo 的依赖脚本另取原生库。复用经 prepare-native-runtime 校验过的离线输入。
    runtime = APP / 'src-tauri/runtime/libzvec_c_api.dylib'
    subprocess.run(['node','scripts/prepare-native-runtime.mjs','--bootstrap','--target',TARGET], cwd=APP, env=env, check=True)
    (target/'TARGET').write_text(TARGET)
    archive = target/'zvec.tar.gz'
    with tarfile.open(archive,'w:gz') as tar:
        tar.add(runtime, arcname=runtime.name)
        tar.add(target/'TARGET',arcname='TARGET')
    env.update(ZVEC_PREBUILT_URL=archive.as_uri())
    config = json.dumps({'identifier': identity(candidate)})
    subprocess.run(['pnpm','exec','tsc','-b','tsconfig.packages.json','--force'],cwd=ROOT,env=env,check=True)
    subprocess.run(['pnpm', 'exec', 'tauri', 'build', '--ci', '--target', TARGET, '--bundles', 'app',
                    '--config', config], cwd=APP, env=env, check=True)
    app, = (target / TARGET / 'release/bundle/macos').glob('*.app')
    return app


def package(out, target, candidate, commit):
    app = compile_app(target, candidate)
    baseline = inspect(app, candidate)
    stage = target/'volume'
    stage.mkdir()
    shutil.copytree(app, stage/app.name, symlinks=True)
    (stage/'Applications').symlink_to('/Applications')
    for file in (CHECKLIST,ROOT/'LICENSE'):
        shutil.copy(file, stage)
    name = filename(candidate)
    disk = target/name
    subprocess.run(['hdiutil','create','-volname',CONFIG['productName'],'-srcfolder',stage,
                    '-fs','HFS+','-format','UDZO',disk], check=True)
    subprocess.run(['hdiutil','verify',disk], check=True)
    mount = target/'mount'
    subprocess.run(['hdiutil','attach','-readonly','-nobrowse','-mountpoint',mount,disk],check=True)
    home = target/'isolated-home'
    home.mkdir()
    try:
        assert os.statvfs(mount).f_flag & os.ST_RDONLY
        assert os.readlink(mount/'Applications') == '/Applications'
        allowed = {app.name,'Applications','LICENSE',CHECKLIST.name,'.fseventsd','.Trashes','.HFS+ Private Directory Data\r'}
        assert not {f.name for f in mount.iterdir()} - allowed, '镜像根目录包含额外文件'
        for file in (CHECKLIST,ROOT/'LICENSE'):
            copy = mount/file.name
            assert not copy.is_symlink() and digest(copy)==digest(file)
        assert inspect(mount/app.name, candidate) == baseline
        installed = home/app.name
        shutil.copytree(mount/app.name,installed,symlinks=True)
    finally:
        subprocess.run(['hdiutil','detach',mount],check=True)
    assert inspect(installed, candidate) == baseline
    check_bridge(installed,home)
    sha = digest(disk)
    assert commit == clean_commit()
    (out/'manifest.json').write_text(json.dumps(baseline,indent=2))
    receipt = dict(commit=commit, version=CONFIG['version'], identifier=identity(candidate), filename=name,
                   sha256=sha, minimum='14.0', architecture='arm64', signature='adhoc', readonly=True,
                   copiedFilesMatch=True, notices=2, offlineMcp=True)
    (out/'inspection.json').write_text(json.dumps(receipt,indent=2))
    shutil.copyfile(disk,out/name)
    assert digest(out/name)==sha
    (out/'SHA256SUMS').write_text(f'{sha}  {name}\n')
    print(sha, name)


def clean_commit():
    assert not subprocess.check_output(['git','status','--porcelain'],cwd=ROOT), '请从干净提交构建'
    return subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip()


def build(candidate=False):
    check_config()
    commit = clean_commit()
    if candidate:
        branch = subprocess.check_output(['git', 'branch', '--show-current'], cwd=ROOT, text=True).strip()
        release_target.candidate(ROOT, branch)
    base = ROOT/'target/verification'
    base.mkdir(parents=True,exist_ok=True)
    out = Path(tempfile.mkdtemp(dir=base,prefix='candidate-mac-' if candidate else 'trial-mac-'))
    print(out, flush=True)
    with tempfile.TemporaryDirectory(prefix='fsl-arm-') as work:
        package(out,Path(work).resolve(),candidate,commit)


if __name__ == '__main__':
    if not __debug__:
        raise SystemExit('请启用 Python 断言')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--candidate',action='store_true',help='构建正式标识候选，默认仅构建隔离验证包')
    build(parser.parse_args().candidate)
