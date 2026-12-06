// Reads an issue and sorts it on four axes: one category (bug, install, port, enhancement,
// question), the operating system, the graphics card, and the port it names. The port labels
// come from board/ports.json, the file the viceboard already reads, so a new port needs no
// change here.
//
// Needs a model key in AI_KEY (an OpenCode Console key, oc_sk_…). Without it this does nothing.

import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

// Go and pay-as-you-go are served from different base URLs. This is Go's; on a balance-funded
// key, set AI_BASE_URL to https://opencode.ai/inference/openai/v1/chat/completions instead.
const MODEL_URL = process.env.AI_BASE_URL || 'https://opencode.ai/inference/go/openai/v1/chat/completions';
const MODEL = process.env.AI_MODEL || 'deepseek-v4.1-flash';

// Every label this workflow owns, apart from port:<id>. The model picks the category and
// needs-info; the OS and the GPU are read out of the text, which always names them.
const LABELS = {
  bug: { color: 'd73a4a', description: "The launcher's own windows, settings, updater or CLI misbehave" },
  install: { color: 'e99695', description: 'Downloading, building, linking or updating a port failed' },
  port: { color: 'fbca04', description: 'A port crashed, would not start, or ran badly' },
  enhancement: { color: 'a2eeef', description: 'A feature, a change or a new port is asked for' },
  question: { color: 'd876e3', description: 'Asks how something works and reports nothing broken' },
  linux: { color: '0e8a16', description: 'Reported on Linux, SteamOS or a Steam Deck' },
  windows: { color: '1d76db', description: 'Reported on Windows' },
  nvidia: { color: '76b900', description: 'The report names an NVIDIA GPU' },
  amd: { color: 'ed1c24', description: 'The report names an AMD GPU' },
  intel: { color: '0071c5', description: 'The report names an Intel GPU' },
  'needs-info': { color: 'd4c5f9', description: 'No log, version or system detail to act on' },
};

// The only answers the model may give for the one category label.
const CATEGORIES = ['bug', 'install', 'port', 'enhancement', 'question'];

const SYSTEM = `You sort issues for ViceLauncher, a Windows and Linux launcher that downloads, builds and runs GTA VI recompilation ports.
Reply with JSON only, no prose and no code fence, in this shape:
{"category":"bug|install|port|enhancement|question","port":"<id from the list> or null","needs_info":true|false,"why":"one short sentence"}
- install: downloading, building, linking or updating a port failed
- port: the port itself crashed, would not start, or ran badly
- bug: the launcher's own windows, UI, settings, update check or CLI misbehave
- enhancement: asks for a feature, a change or a port
- question: asks how something works and reports nothing broken
If a log shows a build or install error, install wins over port. If the title starts with [Suggestion], enhancement.
Set port only when the issue clearly names one of the listed ports, otherwise null.
Set needs_info true when there is no log, no version and no system detail to act on.
Do not report the operating system or the graphics card; other rules read those from the text.`;

// The templates print "(Linux)" or "(Windows)" beside the app version; that beats a passing
// mention of the other platform in the prose.
const OSES = {
  linux: /linux|ubuntu|debian|cachyos|steamos|steam deck|pop!_?os|fedora|nobara|opensuse|tumbleweed|manjaro|garuda|bazzite/i,
  windows: /windows|\bwin ?1[01]\b/i,
};
const GPUS = {
  nvidia: /\bnvidia\b|geforce|\b(rtx|gtx) ?\d/i,
  amd: /radeon|\brx ?\d{3,4}/i,
  intel: /intel (arc|iris|uhd)|\barc a\d/i,
};

export function systemTags(text) {
  const body = String(text ?? '');
  const marked = /\((linux|windows)\)/i.exec(body)?.[1]?.toLowerCase();
  const os = marked ?? Object.keys(OSES).find((name) => OSES[name].test(body)) ?? null;
  const gpu = Object.keys(GPUS).find((name) => GPUS[name].test(body)) ?? null;
  return { os, gpu };
}

const api = async (path, init = {}) => {
  const res = await fetch(`https://api.github.com/repos/${process.env.GITHUB_REPOSITORY}${path}`, {
    ...init,
    headers: {
      Accept: 'application/vnd.github+json',
      Authorization: `Bearer ${process.env.GITHUB_TOKEN}`,
      'X-GitHub-Api-Version': '2022-11-28',
      ...(init.body ? { 'Content-Type': 'application/json' } : {}),
    },
  });
  if (!res.ok) throw new Error(`${init.method || 'GET'} ${path} -> ${res.status} ${await res.text()}`);
  return res.status === 204 ? null : res.json();
};

const norm = (s) => String(s ?? '').toLowerCase().replace(/[^a-z0-9]/g, '');

// Issues carry the error at the end of a long log, so keep both ends.
export function excerpt(body, size = 4000) {
  const text = String(body ?? '');
  if (text.length <= size) return text;
  return `${text.slice(0, 1500)}\n…\n${text.slice(-(size - 1500))}`;
}

export function parseVerdict(reply, ports) {
  let verdict;
  try {
    verdict = JSON.parse(reply.slice(reply.indexOf('{'), reply.lastIndexOf('}') + 1));
  } catch {
    return { category: null, port: null, needsInfo: false, why: 'the model did not answer with JSON' };
  }
  const category = CATEGORIES.includes(verdict?.category) ? verdict.category : null;
  const port = ports.find((p) => norm(p.id) === norm(verdict?.port))?.id ?? null;
  return {
    category,
    port,
    needsInfo: verdict?.needs_info === true,
    why: String(verdict?.why ?? '').slice(0, 300),
  };
}

export function labelsFor({ category, port, needsInfo, os, gpu }) {
  return [
    ...(category ? [category] : []),
    ...(os ? [os] : []),
    ...(gpu ? [gpu] : []),
    ...(port ? [`port:${port}`] : []),
    ...(needsInfo ? ['needs-info'] : []),
  ];
}

const isManaged = (name) => Object.hasOwn(LABELS, name) || name.startsWith('port:');

async function ensureLabels(ports) {
  const wanted = [
    ...Object.entries(LABELS).map(([name, { color, description }]) => ({ name, color, description })),
    ...ports.map((p) => ({ name: `port:${p.id}`, color: 'c5def5', description: `Issues about ${p.name}` })),
  ];
  const have = new Set();
  for (let page = 1; ; page++) {
    const list = await api(`/labels?per_page=100&page=${page}`);
    for (const label of list) have.add(label.name);
    if (list.length < 100) break;
  }
  for (const label of wanted.filter((l) => !have.has(l.name))) {
    await api('/labels', { method: 'POST', body: JSON.stringify(label) });
  }
}

async function ask(issue, ports) {
  const list = ports.map((p) => `- id: ${p.id} | name: ${p.name} | ${p.gpu}${p.repo ? ` | ${p.repo}` : ''}`);
  const res = await fetch(MODEL_URL, {
    method: 'POST',
    headers: {
      Authorization: `Bearer ${process.env.AI_KEY}`,
      'Content-Type': 'application/json',
      'User-Agent': 'vice-triage/1.0',
      // Go requires a stable session id per conversation; this keeps one issue's retries together.
      'x-opencode-session': `vice-triage-${issue.number}`,
    },
    body: JSON.stringify({
      model: MODEL,
      temperature: 0,
      messages: [
        { role: 'system', content: SYSTEM },
        {
          role: 'user',
          content: `Ports:\n${list.join('\n')}\n\nIssue title: ${issue.title}\n\nIssue body:\n${excerpt(issue.body)}`,
        },
      ],
    }),
  });
  if (!res.ok) throw new Error(`model -> ${res.status} ${await res.text()}`);
  const data = await res.json();
  return data.choices?.[0]?.message?.content ?? '';
}

async function triage(number, ports) {
  const issue = await api(`/issues/${number}`);
  const verdict = {
    ...parseVerdict(await ask(issue, ports), ports),
    ...systemTags(`${issue.title}\n${issue.body ?? ''}`),
  };
  const next = labelsFor(verdict);
  const had = issue.labels.map((l) => l.name).filter(isManaged);
  for (const name of had.filter((n) => !next.includes(n))) {
    await api(`/issues/${number}/labels/${encodeURIComponent(name)}`, { method: 'DELETE' });
  }
  const add = next.filter((n) => !had.includes(n));
  if (add.length) {
    await api(`/issues/${number}/labels`, { method: 'POST', body: JSON.stringify({ labels: add }) });
  }
  console.log(`#${number} ${next.join(' ') || 'nothing'} — ${verdict.why} (${issue.title})`);
}

async function targets() {
  if (process.env.ISSUE_NUMBER) return [Number(process.env.ISSUE_NUMBER)];
  const limit = Math.min(Number(process.env.LIMIT || 0), 100);
  if (!limit) return [];
  const list = await api(`/issues?state=all&sort=created&direction=desc&per_page=${limit}`);
  return list.filter((i) => !i.pull_request).map((i) => i.number);
}

async function main() {
  if (!process.env.AI_KEY) {
    console.log('No OPENCODE_API_KEY secret set, so nothing was labelled. See .github/workflows/triage.yml.');
    return;
  }
  const ports = JSON.parse(await readFile(new URL('../board/ports.json', import.meta.url), 'utf8'));
  await ensureLabels(ports);
  let failed = 0;
  for (const number of await targets()) {
    try {
      await triage(number, ports);
    } catch (error) {
      failed++;
      console.error(`#${number} failed: ${error.message}`);
    }
  }
  if (failed) process.exitCode = 1;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  await main();
}
