'use strict';
// VS Code's extension host requires a JavaScript entry point. Analysis stays in Rust.
const vscode = require('vscode');
const fs = require('node:fs/promises');
const path = require('node:path');
const { execFile } = require('node:child_process');
const { promisify } = require('node:util');
const { render, messagePage } = require('./render');
const exec = promisify(execFile);
const MAX_OUTPUT = 128 * 1024 * 1024;
const SUPPORTED = new Set(['c', 'cpp', 'rust']);

function activate(context) {
  const output = vscode.window.createOutputChannel('StackScope');
  let panel, binary, binaryStamp, catalogCache, frameCache = new Map(), buildPromise;
  let timer, revision = 0, currentKey = '', activeSource;
  const storage = context.globalStorageUri.fsPath;
  const engineName = 'stackscope-engine';
  const bundled = context.asAbsolutePath(path.join('engine', 'target', 'release', engineName));
  const built = path.join(storage, 'engine-0.1.0', 'release', engineName);
  const config = () => vscode.workspace.getConfiguration('stackscope');
  const trusted = () => {
    if (!vscode.workspace.isTrusted) throw new Error('Trust this workspace before using StackScope.');
    if (process.platform !== 'linux') throw new Error('StackScope 0.1 supports Linux x86-64 ELF. Use a Linux machine or a VS Code Remote Linux workspace.');
  };
  const alive = async file => { try { await fs.access(file, require('node:fs').constants.X_OK); return true; } catch { return false; } };
  const css = p => p.webview.asWebviewUri(vscode.Uri.joinPath(context.extensionUri, 'media', 'stack.css')).toString();
  function showPanel(reveal = true) {
    if (panel) { if (reveal) panel.reveal(vscode.ViewColumn.Beside, true); return panel; }
    panel = vscode.window.createWebviewPanel('stackscope', 'StackScope', { viewColumn: vscode.ViewColumn.Beside, preserveFocus: true }, {
      enableScripts: false,
      localResourceRoots: [vscode.Uri.joinPath(context.extensionUri, 'media')],
      retainContextWhenHidden: true
    });
    panel.webview.html = messagePage(panel.webview.cspSource, css(panel), 'Select an executable', 'Run StackScope: Select Executable and Open from the Command Palette.');
    panel.onDidDispose(() => { panel = undefined; currentKey = ''; revision++; clearTimeout(timer); });
    return panel;
  }
  function status(title, text, details = '') {
    if (panel) panel.webview.html = messagePage(panel.webview.cspSource, css(panel), title, text, details);
  }
  function sourceEditor(editor = vscode.window.activeTextEditor) {
    return editor && editor.document.uri.scheme === 'file' && SUPPORTED.has(editor.document.languageId) ? editor : undefined;
  }
  function editorSource(editor = sourceEditor()) {
    if (editor) activeSource = editor;
    return editor || (activeSource && !activeSource.document.isClosed ? activeSource : undefined);
  }
  async function buildEngine() {
    trusted();
    if (buildPromise) return buildPromise;
    buildPromise = vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: 'StackScope: building Rust analysis engine' }, async () => {
      const target = path.dirname(path.dirname(built));
      await fs.mkdir(target, { recursive: true });
      const args = ['build', '--manifest-path', context.asAbsolutePath('engine/Cargo.toml'), '--target-dir', target, '--release', '--locked', '--offline'];
      output.appendLine('Building the dependency-free Rust engine with cargo.');
      try {
        const result = await exec('cargo', args, { cwd: context.extensionPath, timeout: 180000, maxBuffer: 8 * 1024 * 1024, env: { ...process.env, CARGO_NET_OFFLINE: 'true' } });
        output.appendLine(result.stdout + result.stderr);
      } catch (e) {
        output.appendLine(String(e.stderr || e));
        throw new Error('Rust engine build failed. Install Rust/Cargo (1.70+), then run StackScope: Build Rust Engine. See Output → StackScope.');
      }
      if (!await alive(built)) throw new Error('Cargo did not produce the expected executable. Check Output → StackScope.');
      vscode.window.showInformationMessage('StackScope Rust engine built.');
      return built;
    });
    try { return await buildPromise; } finally { buildPromise = undefined; }
  }
  async function engine() {
    trusted();
    const custom = config().get('enginePath', '');
    if (custom) {
      if (!path.isAbsolute(custom) || !await alive(custom)) throw new Error('stackscope.enginePath must be an executable absolute path.');
      return custom;
    }
    if (await alive(bundled)) return bundled;
    if (await alive(built)) return built;
    const yes = await vscode.window.showInformationMessage('StackScope needs its local Rust analysis engine. Build it now using Cargo (offline, no external Rust crates)?', 'Build');
    if (yes !== 'Build') throw new Error('Rust engine not built. Use StackScope: Build Rust Engine.');
    return buildEngine();
  }
  async function run(args) {
    const executable = await engine();
    try {
      const { stdout, stderr } = await exec(executable, args, { timeout: 60000, maxBuffer: MAX_OUTPUT, cwd: context.extensionPath, env: { ...process.env, LC_ALL: 'C', DEBUGINFOD_URLS: '' } });
      if (stderr) output.appendLine(stderr);
      return JSON.parse(stdout);
    } catch (e) {
      output.appendLine(String(e.stderr || e));
      throw new Error(String(e.stderr || e.message || e).trim().slice(0, 1000));
    }
  }
  async function stamp(file) {
    const stat = await fs.stat(file, { bigint: true });
    if (!stat.isFile()) throw new Error('Select a regular ELF executable file.');
    return `${file}:${stat.size}:${stat.mtimeNs}:${stat.ino}`;
  }
  function reset() { catalogCache = undefined; frameCache.clear(); currentKey = ''; }
  async function getCatalog(file, source) {
    const now = await stamp(file);
    if (now !== binaryStamp && file === binary) { binaryStamp = now; reset(); }
    const key = now + ':' + (source || '');
    if (catalogCache?.key === key) return catalogCache.promise;
    const promise = run(['catalog', file, ...(source ? [source] : [])]).then(result => {
      if (!Array.isArray(result.functions)) throw new Error('Invalid function catalog.');
      return { functions: result.functions, key, stamp: now };
    });
    catalogCache = { key, promise };
    try { return await promise; } catch (e) { if (catalogCache?.promise === promise) catalogCache = undefined; throw e; }
  }
  async function analyze(file, entry, token, expectedStamp, pc, label) {
    const key = `${expectedStamp}:${entry.id}:${pc || 'representative'}`;
    if (key === currentKey && panel) return;
    let pending = frameCache.get(key);
    if (!pending) {
      currentKey = '';
      status('Analyzing ' + entry.name, 'Reading DWARF and call frame information. The executable is not started.');
      pending = run(['frame', file, entry.id, ...(pc ? [pc] : [])]);
      if (frameCache.size >= 24) frameCache.delete(frameCache.keys().next().value);
      frameCache.set(key, pending);
    }
    try {
      const data = await pending;
      if (token !== revision || file !== binary || !panel) return;
      if (await stamp(file) !== expectedStamp) { reset(); status('Executable changed', 'Re-run StackScope: Refresh Executable after the build completes.'); return; }
      if (token !== revision || file !== binary || !panel) return;
      panel.title = 'StackScope: ' + data.name;
      panel.webview.html = render(data, { csp: panel.webview.cspSource, css: css(panel), binary: file, label });
      currentKey = key;
    } catch (e) { frameCache.delete(key); throw e; }
  }
  async function chooseFunction(editor, token) {
    if (!binary) return selectBinary(editor);
    const file = binary;
    const cat = await getCatalog(file, editor?.document.uri.fsPath);
    if (token !== revision || file !== binary) return;
    if (!cat.functions.length) throw new Error('No functions with a contiguous DWARF PC range were found. Compile with -g -O0.');
    const line = editor ? editor.selection.active.line + 1 : -1;
    const items = cat.functions.map(f => ({ label: f.name, description: `${f.low} – ${f.high}`, detail: `${f.sourceHint || 'source unknown'}${f.declLine ? ':' + f.declLine : ''} | DIE ${f.id}`, f, rank: f.matches?.some(m => m[0] === line) ? 0 : f.matches?.length ? 1 : 2 })).sort((a,b) => a.rank-b.rank || a.label.localeCompare(b.label));
    const selected = await vscode.window.showQuickPick(items, { placeHolder: 'Choose a compiled function (source matches first)', matchOnDescription: true, matchOnDetail: true });
    if (!selected || token !== revision || file !== binary) return;
    await analyze(file, selected.f, token, cat.stamp, undefined, 'Representative CFI state; not a live stack');
  }
  async function cursor(editor, manual = false) {
    editor = editorSource(editor);
    if (!binary) { if (manual) await selectBinary(editor); return; }
    if (!editor || !panel) { if (manual) await chooseFunction(editor, ++revision); return; }
    const token = ++revision;
    const file = binary;
    const line = editor.selection.active.line + 1;
    const cat = await getCatalog(file, editor.document.uri.fsPath);
    if (token !== revision || file !== binary || !panel) return;
    const matches = cat.functions.filter(f => f.matches?.some(m => m[0] === line));
    if (matches.length !== 1) {
      if (manual) return chooseFunction(editor, token);
      // Preserve the last successful diagram, but do not pretend it follows an unmapped cursor.
      if (currentKey) { panel.title = 'StackScope: previous frame (cursor unmapped)'; }
      else status('No unique source mapping', 'Choose a function manually with StackScope: Choose Function.');
      return;
    }
    const entry = matches[0];
    // Auto-follow uses a representative CFI row, not a possibly transient source-line PC.
    // The explicit cursor command evaluates the first recorded PC for that source line.
    const pc = manual ? entry.matches.find(m => m[0] === line)[1] : undefined;
    const label = manual ? `First DWARF PC for source line ${line}; static, not live` : 'Representative CFI state for function at cursor; static, not live';
    const key = `${cat.stamp}:${entry.id}:${pc || 'representative'}`;
    if (key === currentKey && panel) { panel.title = 'StackScope: ' + entry.name; return; }
    await analyze(file, entry, token, cat.stamp, pc, label);
  }
  async function selectBinary(editor = editorSource()) {
    trusted();
    const result = await vscode.window.showOpenDialog({ canSelectMany: false, canSelectFiles: true, canSelectFolders: false, openLabel: 'Analyze ELF executable', defaultUri: editor ? vscode.Uri.file(path.dirname(editor.document.uri.fsPath)) : vscode.workspace.workspaceFolders?.[0]?.uri });
    if (!result?.[0]) return;
    binary = result[0].fsPath; binaryStamp = undefined; reset();
    showPanel();
    status('Reading executable', 'Indexing compiler debug information.');
    const token = ++revision;
    await chooseFunction(editor, token);
  }
  function report(e) {
    currentKey = '';
    output.appendLine(String(e.stack || e));
    status('StackScope could not analyze the file', String(e.message || e));
    vscode.window.showErrorMessage('StackScope: ' + String(e.message || e));
  }
  function command(id, fn) { context.subscriptions.push(vscode.commands.registerCommand(id, async () => { try { await fn(); } catch (e) { report(e); } })); }
  command('stackscope.selectBinary', () => selectBinary(editorSource()));
  command('stackscope.showFunction', () => { const editor = editorSource(); showPanel(); return chooseFunction(editor, ++revision); });
  command('stackscope.showCursor', () => { const editor = editorSource(); showPanel(); return cursor(editor, true); });
  command('stackscope.refresh', async () => { reset(); if (binary) { showPanel(); await cursor(editorSource(), true); } else await selectBinary(editorSource()); });
  command('stackscope.buildEngine', () => buildEngine());
  function follow(editor) {
    if (!sourceEditor(editor)) return;
    activeSource = editor;
    if (!panel || !binary || !config().get('followCursor', true)) return;
    clearTimeout(timer);
    revision++; // invalidate in-flight results immediately
    timer = setTimeout(() => { const token = revision; cursor(editor).catch(e => { if (revision === token + 1) report(e); }); }, 450);
  }
  context.subscriptions.push(output, vscode.window.onDidChangeTextEditorSelection(e => follow(e.textEditor)), vscode.window.onDidChangeActiveTextEditor(follow), { dispose: () => { clearTimeout(timer); revision++; panel?.dispose(); } });
}
module.exports = { activate, deactivate() {} };
