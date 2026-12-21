'use strict';

const { execFile } = require('node:child_process');
const { promisify } = require('node:util');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');

const execute = promisify(execFile);

// Resolve a PATH lookup to an absolute executable before running a task.
// Avoid implicit current-directory lookup on Windows.
async function resolveCompiler(setting, folder, envPath = process.env.PATH) {
  let name = setting.trim() || 'Tara';
  if (name.includes('${workspaceFolder}')) {
    if (!folder) throw new Error('Open a folder or set tara.compilerPath to an absolute path.');
    name = name.replaceAll('${workspaceFolder}', () => folder);
  }
  const windows = process.platform === 'win32';
  if (windows && !name.toLowerCase().endsWith('.exe')) name += '.exe';
  const candidates = path.isAbsolute(name) ? [name] :
    (envPath || '').split(path.delimiter).filter(path.isAbsolute).map(dir => path.join(dir, name));
  if (!path.isAbsolute(name) && /[\\/]/.test(name)) {
    throw new Error('Use an absolute path or ${workspaceFolder} in tara.compilerPath.');
  }
  for (const candidate of candidates) {
    try {
      if (!(await fs.stat(candidate)).isFile()) continue;
      await fs.access(candidate, fs.constants.X_OK);
      return candidate;
    } catch { /* Keep searching PATH. */ }
  }
  throw new Error('Tara compiler not found. Set tara.compilerPath to the Tara executable.');
}

function position(lines, row, column, width = 1) {
  const line = Math.max(0, Math.min(row - 1, lines.length - 1));
  // The compiler counts Unicode scalars. VS Code expects UTF-16 code units.
  const chars = Array.from(lines[line]);
  const index = Math.max(0, Math.min(column - 1, chars.length));
  const start = chars.slice(0, index).join('').length;
  const end = start + chars.slice(index, index + width).join('').length;
  return { line, start, end };
}

function parseError(stderr, source, file) {
  const output = stderr.trimEnd().split(/\r?\n/);
  const lines = source.split(/\r?\n/);
  // Ownership errors can have a verifier context line before the diagnostic.
  for (let i = 0; i < output.length; i++) {
    if (!output[i].startsWith(file + ':')) {
      const other = output[i].match(/^(.+\.tara):(\d+):(\d+): (E\d+) \[[^\]]+\] (.*)$/);
      if (!other || !path.isAbsolute(other[1])) continue;
      const [, target, row, col, code, detail] = other;
      const width = output[i + 2]?.match(/\^+$/)?.[0].length || 1;
      const location = position([output[i + 1] || ''], 1, +col, width);
      const relative = path.relative(path.dirname(file), target);
      const module = relative.slice(0, -5).split(path.sep).join('.');
      const line = lines.findIndex(s => {
        const [verb, name] = s.trim().split(/[\s;]+/);
        return ['import', 'from'].includes(verb) && module === name;
      });
      return { code, message: relative + ':' + row + ':' + col + ' ' + detail,
        ...position(lines, line + 1, 1, lines[line]?.length),
        dependency: { ...location, line: +row - 1, file: target } };
    }
    const match = output[i].slice(file.length).match(/^:(\d+):(\d+): (E\d+) \[[^\]]+\] (.*)$/);
    if (!match) continue;
    const [, row, col, code, message] = match;
    const width = output[i + 2]?.match(/\^+$/)?.[0].length || 1;
    const result = { code, message, ...position(lines, +row, +col, width) };
    const related = output[i + 3]?.match(/:(\d+):(\d+): previous declaration$/);
    if (related) result.previous = position(lines, +related[1], +related[2]);
    return result;
  }
  const message = output[0].replaceAll(file + ': ', '').trim();
  if (!message || message.startsWith('Usage:')) {
    throw new Error('This compiler does not support check. Use Tara 0.13 or later.');
  }
  return { message, ...position(lines, 1, 1) };
}

// Pass the real path for project resolution, but check the in-memory
// revision. Untitled documents have no project, so use a private directory.
async function check(compiler, source, signal, entry) {
  signal.throwIfAborted();
  if (entry) {
    try {
      const job = execute(compiler, ['check', entry, '--stdin'], {
        cwd: path.dirname(entry), signal, timeout: 10000, windowsHide: true, maxBuffer: 4 * 1024 * 1024,
      });
      // Cancellation can close the child pipe before the write finishes.
      job.child.stdin?.on('error', () => {}).end(source);
      await job;
      return undefined;
    } catch (error) {
      if (error.code !== 1) throw error;
      return parseError(error.stderr, source, entry);
    }
  }
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'tara-vscode-'));
  const file = path.join(dir, 'buffer.tara');
  try {
    await fs.writeFile(file, source, { mode: 0o600, signal });
    try {
      await execute(compiler, ['check', file], {
        cwd: dir, signal, timeout: 10000, windowsHide: true, maxBuffer: 4 * 1024 * 1024,
      });
      return undefined;
    } catch (error) {
      if (error.code !== 1) throw error;
      return parseError(error.stderr, source, file);
    }
  } finally {
    await fs.rm(dir, { recursive: true, force: true, maxRetries: 3 });
  }
}

async function packageSymbols(compiler, entry, name, signal) {
  const args = ['packages', entry];
  if (name) args.push(name);
  const { stdout } = await execute(compiler, args, {
    cwd: path.dirname(entry), signal, windowsHide: true, timeout: 5000, maxBuffer: 1024 * 1024,
  });
  return new Map(Object.entries(JSON.parse(stdout)));
}

module.exports = { resolveCompiler, parseError, check, packageSymbols };
