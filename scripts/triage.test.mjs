// node --test scripts/triage.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';

import { excerpt, labelsFor, parseVerdict } from './triage.mjs';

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
  const reply = '```json\n{"category":"install","port":"VIctory xmem","why":"build failed"}\n```';
  assert.deepEqual(parseVerdict(reply, ports), {
    category: 'install',
    port: 'victory-xmem',
    why: 'build failed',
  });
});

test('parseVerdict drops a category it does not know and a port it cannot place', () => {
  const reply = '{"category":"critical","port":"half life","why":"?"}';
  assert.deepEqual(parseVerdict(reply, ports), { category: null, port: null, why: '?' });
});

test('parseVerdict survives an answer that is not JSON', () => {
  const verdict = parseVerdict('I think this is a bug.', ports);
  assert.equal(verdict.category, null);
  assert.equal(verdict.port, null);
});

test('labelsFor puts one category and one port label on the issue', () => {
  assert.deepEqual(labelsFor({ category: 'port', port: 'darner' }), ['port', 'port:darner']);
  assert.deepEqual(labelsFor({ category: 'question', port: null }), ['question']);
  assert.deepEqual(labelsFor({ category: null, port: null }), []);
});
