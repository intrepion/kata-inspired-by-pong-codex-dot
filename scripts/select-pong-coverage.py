"""Decide which non-gating coverage reports need to run for a pull request."""
from pathlib import Path
import subprocess
import sys

SHARED = ('crates/pong-core/', 'crates/pong-scenario/', 'scenarios/', 'Cargo.toml', 'Cargo.lock')
WEB = ('experiments/web-ui-common/', 'crates/pong-wasm/', 'clients/web-wasm/')
NATIVE = ('experiments/low-level-common/', 'crates/pong-benchmark/')
TEST_BROWSER = ('tests/coverage-ts-canvas/package.json', 'tests/coverage-ts-canvas/package-lock.json')
REPORTS = {
    'canvas': ('tests/coverage-ts-canvas/', 'game.ts', 'game.js', 'index.html', 'style.css',
               'scripts/serve.cjs', 'tsconfig.json', 'package.json', 'package-lock.json', 'scenarios/'),
    'core': ('crates/pong-core/', 'tests/coverage-pong-core/', 'Cargo.toml', 'Cargo.lock'),
    'scenario': ('tests/coverage-pong-scenario/', *SHARED),
    'wasm': ('tests/coverage-pong-wasm/', 'crates/pong-wasm/', *SHARED),
    'wasm_browser': ('tests/coverage-wasm-browser/', *TEST_BROWSER, 'crates/pong-wasm/', 'clients/web-wasm/', *SHARED),
    'web_controller': ('tests/coverage-web-ui-common/', 'experiments/web-ui-common/', *SHARED),
    'leptos': ('tests/coverage-leptos/', 'experiments/leptos/', 'vendor/tachys-0.2.19/',
               'scripts/build-web-framework.sh', *TEST_BROWSER, *WEB, *SHARED),
    'low_level': ('tests/coverage-low-level/', 'experiments/low-level-common/', *SHARED),
    'ratatui': ('tests/coverage-ratatui/', 'experiments/ratatui/', 'scripts/verify-ratatui-enhanced-pty.py', *SHARED),
    'timer': ('tests/coverage-benchmark/', 'crates/pong-benchmark/', 'Cargo.toml', 'Cargo.lock'),
    'softbuffer_linux': ('tests/coverage-softbuffer/', 'experiments/softbuffer/', 'vendor/softbuffer-0.4.8/',
                         *NATIVE, *SHARED),
    'raylib': ('tests/coverage-raylib/', 'tests/coverage-softbuffer/private_x11.py',
               'experiments/raylib-rs/', *SHARED, 'crates/pong-benchmark/'),
}

# Reserve names for native adapters so adding a report need not force a full
# optional rerun solely to register the client in this selector.
NATIVE_CLIENTS = {
    "sdl3": "experiments/sdl3/",
    "ash": "experiments/ash/",
    "bevy": "clients/bevy/",
    "blue_engine": "experiments/blue-engine/",
    "bracket_lib": "experiments/bracket-lib/",
    "macroquad": "clients/macroquad/",
    "miniquad": "experiments/miniquad/",
    "piston": "experiments/piston/",
    "pixels": "experiments/pixels/",
    "wgpu": "experiments/wgpu/",
    "native_kotlin": "experiments/native-kotlin/",
    "native_swift": "experiments/native-swift/",
}
for name, client in NATIVE_CLIENTS.items():
    REPORTS[name] = (client, f"tests/coverage-{name.replace('_', '-')}/",
                     "tests/coverage-softbuffer/private_x11.py", *NATIVE, *SHARED)


def affected(path, rule):
    return path.startswith(rule) if rule.endswith('/') else path == rule


def select(paths):
    if not paths or 'scripts/select-pong-coverage.py' in paths:
        return set(REPORTS)
    if paths == {'.github/workflows/gameplay-tests.yml'}:
        return set(REPORTS)
    return {name for name, rules in REPORTS.items()
            if any(affected(path, rule) for path in paths for rule in rules)}


def main(destination):
    try:
        changed = subprocess.check_output(
            ['git', 'diff', '--name-only', '-z', '--no-renames', 'HEAD^1', 'HEAD'],
            stderr=subprocess.DEVNULL,
        ).decode().split('\0')
        paths = set(filter(None, changed))
    except (subprocess.SubprocessError, UnicodeError):
        paths = set()
    picked = select(paths)
    with Path(destination).open('a', encoding='utf-8') as stream:
        for name in REPORTS:
            print(f'{name}={str(name in picked).lower()}', file=stream)
    print('Optional coverage:', ', '.join(sorted(picked)) or 'no relevant changes')


if __name__ == '__main__':
    main(sys.argv[1])
