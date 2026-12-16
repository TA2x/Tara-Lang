'use strict';

const { createVSIX } = require('@vscode/vsce');
const fs = require('node:fs/promises');
const path = require('node:path');
const os = require('node:os');
const { name, version } = require('../package.json');

async function main() {
  const root = path.resolve(__dirname, '..');
  const stage = await fs.mkdtemp(path.join(os.tmpdir(), 'tara-package-'));
  try {
    for (const item of ['package.json', 'language-configuration.json', 'README.md', 'icons', 'src', 'snippets', 'syntaxes', 'themes']) {
      await fs.cp(path.join(root, item), path.join(stage, item), { recursive: true });
    }
    await fs.copyFile(path.resolve(root, '../../LICENSE.txt'), path.join(stage, 'LICENSE.txt'));
    const packagePath = path.join(root, name + '-' + version + '.vsix');
    await createVSIX({ cwd: stage, packagePath, dependencies: false, githubBranch: 'master' });
    console.log('Created', packagePath);
  } finally {
    await fs.rm(stage, { recursive: true, force: true });
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
