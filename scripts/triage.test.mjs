// node --test scripts/triage.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';

import { excerpt, labelsFor, parseVerdict, systemTags } from './triage.mjs';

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
