'use strict';

const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { runTests } = require('@vscode/test-electron');

async function main() {
  const root = path.resolve(__dirname, '..');
  const compiler = process.env.TARA_BIN || path.resolve(root, '../../target/release',
    process.platform === 'win32' ? 'Tara.exe' : 'Tara');
  await fs.access(compiler);
  const temp = await fs.mkdtemp(path.join(os.tmpdir(), 'tara-test-'));
  try {
    const folder = path.join(temp, 'test workspace');
    await fs.mkdir(path.join(folder, '.vscode'), { recursive: true });
    await fs.writeFile(path.join(folder, '.vscode/settings.json'), JSON.stringify({
      'tara.compilerPath': compiler,
      // The isolated editor can start a fresh login shell. Give tasks the
      // same Rust toolchain as the process that launched this test.
      ['terminal.integrated.env.' + ({ win32: 'windows', darwin: 'osx' }[process.platform] || 'linux')]: {
        PATH: process.env.PATH, RUSTUP_HOME: process.env.RUSTUP_HOME,
      },
      'files.eol': '\n',
    }));
    await runTests({
      vscodeExecutablePath: process.env.VSCODE_EXECUTABLE,
      extensionDevelopmentPath: process.env.TARA_EXTENSION_DIR || root,
      extensionTestsPath: path.join(__dirname, 'host.js'),
      extensionTestsEnv: { TARA_TEST_FOLDER: folder, TARA_HOME: path.join(temp, 'home'), TARA_BIN: compiler },
      launchArgs: [folder, '--disable-extensions', '--disable-workspace-trust', '--disable-gpu',
        '--user-data-dir=' + path.join(temp, 'profile'), '--extensions-dir=' + path.join(temp, 'extensions')],
    });
  } finally {
    await fs.rm(temp, { recursive: true, force: true, maxRetries: 3 });
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
