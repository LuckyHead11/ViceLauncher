// node --test scripts/triage.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';

import { excerpt, fromTemplate, labelsFor, parseVerdict, systemTags } from './triage.mjs';

const ports = [
  { id: 'victory-xmem', name: 'VIctory-xmem' },
  { id: 'whiplash-amd', name: 'Whiplash (AMD)' },
];

test('excerpt keeps the start and the end of a long log', () => {
  const body = `head ${'x'.repeat(5000)} tail`;
  const short = excerpt(body);
  assert.ok(short.length < body.length);
  assert.ok(short.startsWith('head '));
  assert.ok(short.endsWith(' tail'));
  assert.equal(excerpt('short'), 'short');
});

test('parseVerdict reads JSON out of a code fence', () => {
  const reply = '```json\n{"category":"install","port":"VIctory xmem","needs_info":false,"why":"build failed"}\n```';
  assert.deepEqual(parseVerdict(reply, ports), {
    category: 'install',
    port: 'victory-xmem',
    needsInfo: false,
    why: 'build failed',
  });
});

test('parseVerdict drops a category it does not know and a port it cannot place', () => {
  const reply = '{"category":"critical","port":"half life","needs_info":true,"why":"?"}';
  assert.deepEqual(parseVerdict(reply, ports), { category: null, port: null, needsInfo: true, why: '?' });
});

test('parseVerdict survives an answer that is not JSON', () => {
  const verdict = parseVerdict('I think this is a bug.', ports);
  assert.equal(verdict.category, null);
  assert.equal(verdict.port, null);
  assert.equal(verdict.needsInfo, false);
});

test('fromTemplate sorts the launcher install report without a model', () => {
  const body = [
    '**What happened**',
    'Install failed for **VIctory xmem** (`lobomfz/VIctory-xmem`).',
    '',
    '**Error**',
    '```',
    'setup.sh exited with 1. See the log.',
    '```',
    '',
    '**App**',
    '- ViceLauncher 2.1.4 (Linux)',
    '- Arch Linux · Radeon RX 6800/6800 XT (16 GB) · AMD Ryzen 5 7500F',
    '',
    '**Log (last lines)**',
    '```',
    'setup.sh',
    'install first: rustup',
    '```',
  ].join('\r\n');
  assert.deepEqual(fromTemplate(body, ports), {
    category: 'install',
    port: 'victory-xmem',
    needsInfo: false,
    why: 'launcher report',
  });
});

test('fromTemplate falls back to the port name when the report has no repo', () => {
  const body = '**What happened**\r\nInstall failed for **GIMZZY** (``).\r\n\r\n**Log (last lines)**\r\n```\r\nboom\r\n```';
  assert.deepEqual(fromTemplate(body, ports), {
    category: 'install',
    port: null,
    needsInfo: false,
    why: 'launcher report',
  });
});

test('fromTemplate still finds the log when the launcher cut it off mid-stream', () => {
  const body = '**What happened**\nInstall failed for **VIctory xmem** (`lobomfz/VIctory-xmem`).\n\n**Log (last lines)**\n```\nConfigurando libfl2:amd64 (2\n…(truncated)';
  assert.equal(fromTemplate(body, ports).needsInfo, false);
});

test('fromTemplate marks a report whose log is empty as needing info', () => {
  const body = '**What happened**\nInstall failed for **DexNom** (``).\n\n**Log (last lines)**\n```\n```';
  assert.equal(fromTemplate(body, ports).needsInfo, true);
});

test('fromTemplate sorts a filled-in install form', () => {
  const body = '### Port\n\nVictory-Xmem\n\n### What the launcher said\n\nsetup.sh\n\n### Install log\n\n```text\nboom\n```';
  assert.deepEqual(fromTemplate(body, ports), {
    category: 'install',
    port: 'victory-xmem',
    needsInfo: false,
    why: 'filled-in issue form',
  });
});

test('fromTemplate sorts a filled-in port crash form', () => {
  const body = "### Port\n\nVIctory xmem\n\n### Exit code shown by the launcher\n\n5 (0x00000005)\n\n### The port's log\n\n```text\nsignal\n```";
  assert.deepEqual(fromTemplate(body, ports), {
    category: 'port',
    port: 'victory-xmem',
    needsInfo: false,
    why: 'filled-in issue form',
  });
});

test('fromTemplate sorts a filled-in launcher bug form', () => {
  const body = '### ViceLauncher version\n\n2.1.4\n\n### What happened\n\nThe window will not open.\n\n### Diagnostics\n\nlog line';
  assert.deepEqual(fromTemplate(body, ports), {
    category: 'bug',
    port: null,
    needsInfo: false,
    why: 'filled-in issue form',
  });
});

test('fromTemplate sorts a launch failure as a port crash', () => {
  const body = '**What happened**\r\nLaunch failed for **VIctory-NVIDIA** (`trustno1-coder/VIctory-NVIDIA`).\r\n\r\n**Log (last lines)**\r\n```\r\nExit code -1073741819\r\n```';
  assert.deepEqual(fromTemplate(body, ports), {
    category: 'port',
    port: null,
    needsInfo: false,
    why: 'launcher report',
  });
});

test('fromTemplate takes the suggestion marker in the title', () => {
  assert.deepEqual(fromTemplate('https://github.com/eikkapine/jaxe/tree/main', ports, '[Suggestion] eikkapine Jaxe'), {
    category: 'enhancement',
    port: null,
    needsInfo: false,
    why: 'suggestion marker in the title',
  });
});

test('fromTemplate leaves free text to the model', () => {
  assert.equal(fromTemplate('plssss add it to the launcher for linux', ports), null);
  assert.equal(fromTemplate('', ports), null);
  assert.equal(fromTemplate(null, ports), null);
});

test('labelsFor puts one label per axis on the issue', () => {
  assert.deepEqual(
    labelsFor({ category: 'install', os: 'linux', gpu: 'amd', port: 'victory-xmem', needsInfo: false }),
    ['install', 'linux', 'amd', 'port:victory-xmem'],
  );
  assert.deepEqual(labelsFor({ category: 'question', port: null, needsInfo: true }), ['question', 'needs-info']);
  assert.deepEqual(labelsFor({ category: null, port: null, needsInfo: false }), []);
});

test('systemTags reads the Windows app line', () => {
  const body = '**App**\n- ViceLauncher 2.1.4 (Windows)\n- Windows 11 Pro · NVIDIA GeForce RTX 5070 Ti (16 GB)';
  assert.deepEqual(systemTags(body), { os: 'windows', gpu: 'nvidia' });
});

test('systemTags reads a Linux distro and a Radeon card', () => {
  const body = '- ViceLauncher 2.1.4 (Linux)\n- CachyOS · Radeon RX 7900 XT/7900 XTX (16 GB) · AMD Ryzen 9 5900X';
  assert.deepEqual(systemTags(body), { os: 'linux', gpu: 'amd' });
});

test('systemTags does not call an AMD CPU an AMD GPU', () => {
  assert.deepEqual(systemTags('Windows 11 Home · AMD Ryzen 7 7800X3D · 63 GB RAM'), {
    os: 'windows',
    gpu: null,
  });
});

test('systemTags lets the app line beat a passing mention of the other platform', () => {
  assert.equal(systemTags('ViceLauncher 2.1.4 (Linux)\nit works on Windows but not here').os, 'linux');
});

test('systemTags reads an older issue whose app line has no (Windows) marker', () => {
  const body = '**App**\n- ViceLauncher 2.0.2\n- Windows 11 Home · NVIDIA GeForce RTX 5070 Ti (16 GB)';
  assert.deepEqual(systemTags(body), { os: 'windows', gpu: 'nvidia' });
});

test('systemTags leaves an unnamed integrated GPU alone', () => {
  const body = '- ViceLauncher 2.1.4 (Linux)\n- Ubuntu 26.04.1 LTS · AMD Raphael (0 GB) · AMD Ryzen 5 7600X';
  assert.deepEqual(systemTags(body), { os: 'linux', gpu: null });
});

test('systemTags leaves an issue with no system details bare', () => {
  assert.deepEqual(systemTags('plssss add it to the launcher for linux'), { os: 'linux', gpu: null });
  assert.deepEqual(systemTags('please add this port'), { os: null, gpu: null });
});
