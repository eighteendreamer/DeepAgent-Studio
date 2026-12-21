"""Build deterministic GitHub Release assets from verified local videos. No network."""
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile, ZipInfo

DESKTOP = Path(__file__).resolve().parents[1]
MEDIA = DESKTOP / 'src-tauri/resources/pets/dsh-pet'
INDEX = DESKTOP / 'src-tauri/pet-packs.json'


def build():
    catalog = json.loads((MEDIA / 'catalog.json').read_text(encoding='utf8'))
    tag = 'pets-v' + catalog['resourceVersion']
    output = DESKTOP / 'target/pet-packs' / tag
    output.mkdir(parents=True, exist_ok=True)
    packs = {}
    for pet in catalog['characters']:
        key = pet['id']
        if key == 'blue-maid':
            continue
        if not key.isascii() or not key.isalnum() or key in packs:
            raise ValueError(key)
        prefix = f'ai-pet-7in1/{key}/'
        files = [f for f in catalog['files'] if f['path'].startswith(prefix)]
        videos = [f for f in files if f['path'].endswith('.webm')]
        if not files or {f['path'] for f in videos} != {a['file'] for a in pet['actions'].values()}:
            raise ValueError(f'Invalid animation list for {key}')
        notices = [f for f in catalog['files'] if f['path'].startswith('ai-pet-7in1/') and f['path'].count('/') == 1]
        archive = output / f'{key}.zip'
        temporary = archive.with_suffix('.tmp')
        with ZipFile(temporary, 'w') as z:
            for item in sorted(files + notices, key=lambda x: x['path']):
                name = item['path']
                data = (MEDIA / name).read_bytes()
                if len(data) != item['bytes'] or hashlib.sha256(data).hexdigest() != item['sha256']:
                    raise ValueError(f'Invalid asset: {name}')
                entry = ZipInfo(name)
                entry.create_system = 3
                entry.external_attr = 0o100644 << 16
                z.writestr(entry, data)
        temporary.replace(archive)
        with archive.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        packs[key] = {'bytes': archive.stat().st_size, 'sha256': digest}
        print(archive.name, len(files), packs[key]['bytes'], digest)
    INDEX.write_text(json.dumps({'tag': tag, 'packs': packs}, indent=2) + '\n', encoding='utf8', newline='\n')


if __name__ == '__main__':
    build()
