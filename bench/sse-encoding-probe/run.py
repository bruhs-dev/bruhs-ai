"""Build separate constructor/allocation probes, then run without builders."""
import hashlib
import json
import math
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CRATE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
from probe_artifacts import cargo_locks, probe_binary

os.chdir(ROOT)
if not __debug__:
    raise SystemExit('Python assertions must be enabled to verify this study')
if len(sys.argv) != 2:
    raise SystemExit('Usage: python3 bench/sse-encoding-probe/run.py target/<new-study-directory>')
out = Path(sys.argv[1]).resolve()
assert out.is_relative_to(ROOT / 'target') and not out.exists(), 'Use a new directory under target; retain previous studies'
out.mkdir(parents=True)
sha = lambda path: hashlib.sha256(Path(path).read_bytes()).hexdigest()
paths = sorted((CRATE / 'src').rglob('*.rs'))
paths += [CRATE / name for name in ('Cargo.toml', 'Cargo.lock', 'run.py', 'probe_artifacts.py', 'README.md')]
paths += [ROOT / 'Cargo.lock', ROOT / 'scripts/cargo_artifact.py', ROOT / 'crates/bruhs-core/src/models/task.rs',
          ROOT / 'crates/bruhs-server/src/sse.rs']
if (ROOT / 'rust-toolchain.toml').is_file():
    paths.append(ROOT / 'rust-toolchain.toml')
manifest = {str(path.relative_to(ROOT)): sha(path) for path in paths}
(out / 'sources.json').write_text(json.dumps({'captured_unix_ns': time.time_ns(), 'source_sha256': manifest,
    'scope': 'Probe, production model and SSE module, and lockfiles. The standalone lock pins registry Axum. Transitive sources are excluded.'}, indent=2) + '\n')
for path in paths:
    copy = out / 'source' / path.relative_to(ROOT)
    copy.parent.mkdir(parents=True, exist_ok=True)
    copy.write_bytes(path.read_bytes())

def verify():
    assert all(sha(ROOT / path) == expected for path, expected in manifest.items()), 'Source changed during study'

def command(name, args, build_mode=None):
    verify()
    if build_mode:
        args = [*args, '--message-format=json-render-diagnostics']
    start = time.time_ns()
    with (out / (name + '.log')).open('w') as log:
        if build_mode:
            messages = out / (name + '.jsonl')
            with messages.open('w') as stream:
                result = subprocess.run(args, stdout=stream, stderr=log)
        else:
            result = subprocess.run(args, stdout=log, stderr=subprocess.STDOUT)
    receipt = {'args': args, 'exit_code': result.returncode, 'started_unix_ns': start,
               'finished_unix_ns': time.time_ns(), 'log_sha256': sha(out / (name + '.log')),
               'sources_sha256': sha(out / 'sources.json')}
    if result.returncode == 0 and build_mode:
        with messages.open() as stream:
            artifact = probe_binary(map(json.loads, stream), CRATE / 'Cargo.toml', build_mode)
        staged = out / build_mode
        staged.write_bytes(artifact.read_bytes())
        staged.chmod(0o755)
        receipt.update(artifact=str(artifact), messages_sha256=sha(messages), binary_sha256=sha(staged))
    (out / (name + '-receipt.json')).write_text(json.dumps(receipt, indent=2) + '\n')
    assert result.returncode == 0, f'{name} failed; inspect retained log'
    verify()
    return receipt

base = ['--locked', '--manifest-path', str(CRATE / 'Cargo.toml'), '--target-dir', str(ROOT / 'target')]
command('test', ['cargo', 'test', *base, '--all-features'])
command('clippy', ['cargo', 'clippy', *base, '--all-targets', '--all-features', '--', '-D', 'warnings'])
builds = {
    'timing': command('timing-build', ['cargo', 'build', *base, '--release'], 'timing'),
    'allocations': command('allocation-build', ['cargo', 'build', *base, '--release', '--features', 'count-allocations'], 'allocations'),
}
assert builds['timing']['binary_sha256'] != builds['allocations']['binary_sha256'], 'Probe binaries are identical'

def workers():
    found = []
    for line in subprocess.check_output(['ps', '-axo', 'pid=,comm='], text=True).splitlines():
        parts = line.split(None, 1)
        if len(parts) != 2: continue
        path = Path(parts[1])
        if path.name in ['cargo', 'rustc', 'rustc-real'] or (str(ROOT / 'target') in str(path) and (path.name.startswith('performance-') or path.name in ['timing', 'allocations', 'sse-encoding-probe'])):
            found.append(line.strip())
    return found

def measure(mode, order, lock_paths):
    assert not workers(), workers()
    tag = mode + '-' + order
    args = [str(out / mode)] + (['reverse'] if order == 'reverse' else [])
    digest = builds[mode]['binary_sha256']
    assert sha(out / mode) == digest, f'{mode} executable changed after build'
    receipt = command(tag, args)
    assert sha(out / mode) == digest, f'{mode} executable changed during measurement'
    assert not workers(), workers()
    text = (out / (tag + '.log')).read_text()
    prefix = 'SSE_ENCODING ' if mode == 'timing' else 'SSE_ALLOC '
    rows = [json.loads(line.removeprefix(prefix)) for line in text.splitlines() if line.startswith(prefix)]
    assert len(rows) == 306 and 'SSE_CONTRACTS ' in text
    cases = {(r['shape'], r['records'], r['named'], r['method']) for r in rows}
    assert len(cases) == len(rows), f'{tag} contains duplicate observations'
    receipt.update({'binary_sha256': digest, 'lock_paths': lock_paths, 'workers_postflight': workers(), 'rows': rows})
    (out / (tag + '-receipt.json')).write_text(json.dumps(receipt, indent=2) + '\n')
    print(tag, 'passed', flush=True)
    return rows

assert not workers(), workers()
cohorts = {}
with cargo_locks(ROOT / 'target', [Path(build['artifact']) for build in builds.values()]) as lock_paths:
    for mode, order in [('timing', 'forward'), ('allocations', 'forward'), ('allocations', 'reverse'), ('timing', 'reverse')]:
        cohorts[mode + '-' + order] = measure(mode, order, lock_paths)
comparisons = {}
fingerprints = {}
for order in ['forward', 'reverse']:
    rows = {}
    for row in cohorts['timing-' + order]:
        key = f"{row['shape']}/{row['records']}/{row['named']}"
        samples = sorted(row['samples_ms'])
        assert len(samples) == 30 and row['warmups'] == 5
        rows.setdefault(key, {})[row['method']] = {**row, 'summary_ms': {f'p{q}': samples[math.ceil(len(samples) * q / 100) - 1] for q in [50, 95, 99]}}
    for row in cohorts['allocations-' + order]:
        key = f"{row['shape']}/{row['records']}/{row['named']}"
        timing = rows[key][row['method']]
        for field in ['raw_frame_sha256', 'raw_frame_bytes']:
            assert row[field] == timing[field], f'{key} changed between timing and allocation runs'
        timing['counts'] = row['counts']
        assert row['counts']['live_bytes_at_end'] == 0
    for key, methods in rows.items():
        assert len(methods) == 9
        for row in methods.values():
            signature = (row['raw_frame_sha256'], row['raw_frame_bytes'])
            assert key not in fingerprints or fingerprints[key] == signature
            fingerprints[key] = signature
    comparisons[order] = rows
for key, methods in comparisons['forward'].items():
    for method, row in methods.items():
        assert row['counts'] == comparisons['reverse'][key][method]['counts']
(out / 'comparison.json').write_text(json.dumps({'status': 'passed', 'comparisons': comparisons,
    'primary_intervals': 18360, 'excluded_warmups': 3060, 'allocation_observations': 612,
    'scope': 'Separate constructor-only timing/allocation binaries. Actual task models; full raw-frame/error parity. No registry/network/client cost, RSS, native/browser frames or whole-action acceptance.'}, indent=2) + '\n')
print('Verified both method/data orders, raw frames, allocation counts and all constructor samples.', flush=True)
