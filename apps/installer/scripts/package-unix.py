"""Wrap a native Tauri desktop build without touching updater assets."""
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / 'apps/desktop/src-tauri'
INSTALLER = ROOT / 'apps/installer/src-tauri'
OUT = ROOT / 'target/installer-package/output'


def run(*args, **kwargs):
    subprocess.run(args, check=True, cwd=ROOT, **kwargs)


def build(payload, target, executable, expanded=0):
    env = dict(os.environ, DEEPAGENT_INSTALLER_PAYLOAD=str(payload),
               DEEPAGENT_INSTALLER_BYTES=str(expanded))
    run('cargo', 'build', '--locked', '--release', '-p', 'deepagent-installer',
        '--features', 'gui,custom-protocol', '--bin', 'deepagent-installer',
        '--target', target, '--target-dir', ROOT / 'target', env=env)
    shutil.copy2(ROOT / 'target' / target / 'release/deepagent-installer', executable)


def linux(stage, target, version):
    bundle = DESKTOP / 'target/release/bundle/appimage'
    images = list(bundle.glob('*.AppImage'))
    if len(images) != 1 or f'_{version}_' not in images[0].name:
        raise ValueError('Expected exactly one matching desktop AppImage')
    with images[0].open('rb') as f:
        header = f.read(20)
    if header[:4] != b'\x7fELF' or header[8:11] != b'AI\x02' or header[18:20] != b'\x3e\x00':
        raise ValueError('Expected an x86_64 Type 2 AppImage')
    folder = stage / 'DeepAgent Studio Setup'
    folder.mkdir()
    payload = folder / 'desktop.payload'
    shutil.copyfile(images[0], payload)
    build(payload, target, folder / 'deepagent-installer')
    archive = stage / 'DeepAgent-Studio-Setup-linux-x64.tar.gz'
    with tarfile.open(archive, 'w:gz') as tar:
        tar.add(folder, arcname=folder.name)
    return archive


def macos(stage, target, version):
    arch = 'arm64' if target.startswith('aarch64-') else 'x86_64'
    app = DESKTOP / 'target' / target / 'release/bundle/macos/DeepAgent Studio.app'
    info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    if (info['CFBundleIdentifier'] != 'com.deepagent.studio' or
            info['CFBundleExecutable'] != 'deepagent-desktop' or
            info['CFBundleShortVersionString'] not in (version, version.split('-')[0])):
        raise ValueError('Unexpected desktop application bundle')
    run('lipo', app / 'Contents/MacOS/deepagent-desktop', '-verify_arch', arch)
    setup = stage / 'DeepAgent Studio Setup.app'
    contents = setup / 'Contents'
    resources = contents / 'Resources'
    resources.mkdir(parents=True)
    (contents / 'MacOS').mkdir()
    payload = resources / 'desktop.payload'
    run('ditto', '-c', '-k', '--keepParent', app, payload)
    size = sum(p.stat().st_size for p in app.rglob('*') if p.is_file())
    build(payload, target, contents / 'MacOS/deepagent-installer', size)
    shutil.copyfile(DESKTOP / 'icons/icon.icns', resources / 'icon.icns')
    (contents / 'Info.plist').write_bytes(plistlib.dumps({
        'CFBundleIdentifier': 'com.deepagent.studio.installer',
        'CFBundleName': setup.stem, 'CFBundlePackageType': 'APPL',
        'CFBundleExecutable': 'deepagent-installer', 'CFBundleIconFile': 'icon.icns',
        'CFBundleVersion': version.split('-')[0], 'CFBundleShortVersionString': version.split('-')[0],
        'NSHighResolutionCapable': True,
    }))
    # Ad-hoc signing provides bundle integrity, not Developer ID or notarization.
    run('codesign', '--force', '--sign', '-', setup)
    run('codesign', '--verify', '--strict', setup)
    archive = stage / f'DeepAgent-Studio-Setup-macos-{arch}.zip'
    run('ditto', '-c', '-k', '--keepParent', setup, archive)
    return archive


def main(target):
    version = json.loads((DESKTOP / 'tauri.conf.json').read_text(encoding='utf-8'))['version']
    if version != json.loads((INSTALLER / 'tauri.conf.json').read_text(encoding='utf-8'))['version']:
        raise ValueError('Desktop and installer versions differ')
    if sys.platform == 'darwin' and target in ('aarch64-apple-darwin', 'x86_64-apple-darwin'):
        package = macos
    elif sys.platform == 'linux' and target == 'x86_64-unknown-linux-gnu':
        package = linux
    else:
        raise ValueError('Unsupported installer host or target')
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=OUT) as folder:
        archive = package(Path(folder), target, version)
        output = archive.replace(OUT / archive.name)
    print(output)
    if os.environ.get('GITHUB_OUTPUT'):
        with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8') as outputs:
            print(f'archive={output}', file=outputs)


if __name__ == '__main__':
    main(sys.argv[1])
