// node eval/bench/board-spec-2612/ideal_from_mockup.mjs <mockup dir> <out dir>
// The hand-written ideal boards of the board-spec mockup (promo/mockup/ideal-board-1217, kept out of the repository)
// as reference files: every item once, with the strip column it stands in (decision, action, open, given) or none
// for a topic's point, the topic, and the transcript turns it rests on. A board in both the General style
// (data-ami.js, data-ali.js) and a scene's (data-scene.js) is written in both, as `boards.<scene>`.
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';

const [dir, out] = process.argv.slice(2);
const window = {};
vm.createContext(window);
window.window = window;
for (const f of ['data-ami.js', 'data-ali.js', 'data-scene.js']) vm.runInContext(fs.readFileSync(path.join(dir, f), 'utf8'), window);
const { BOARDS, SB } = window;

// The mockup's item kinds as strip columns: a struck or dropped option, a pro or con, a fact or an idea stays in its topic.
const ROLE = { dec: 'decision', pick: 'decision', given: 'given', act: 'action', q: 'open', vs: 'open', risk: 'open', block: 'blocker', key: 'key', qa: 'question', fol: 'followup' };

function items(list, topic, inStrip) {
  const out = [];
  for (const i of list) {
    const role = inStrip ? (ROLE[i.k] || null) : (ROLE[i.k] && ['dec', 'given', 'q', 'vs', 'risk'].includes(i.k) ? ROLE[i.k] : null);
    if (i.k === 'pick') {
      // The chosen option is the decision; the others were dropped, and stay as points of their topic.
      for (const o of i.opts) out.push({ text: `${i.t}: ${o.t}`, role: o.on ? 'decision' : null, kind: o.on ? 'pick' : 'dropped', topic, ev: o.ev || [] });
    } else if (i.k === 'vs') {
      out.push({ text: i.t, role: 'open', kind: 'vs', topic, ev: i.opts.flatMap(o => o.ev || []) });
      for (const o of i.opts) out.push({ text: o.t, role: null, kind: 'option', who: o.who, topic, ev: o.ev || [] });
    } else {
      const text = i.k === 'qa' ? `${i.t} — ${i.a}` : i.k === 'block' && i.fix ? i.t : i.t;
      out.push({ text, role, kind: i.k, who: i.who, due: i.due, topic, ev: i.ev || [] });
      if (i.k === 'block' && i.fix) out.push({ text: `${i.fix.who} · ${i.fix.t}`, role: 'action', kind: 'act', topic, ev: i.ev || [] });
    }
  }
  return out;
}

function general(b) {
  const all = b.topics.flatMap(t => items(t.items, t.t, false));
  all.push(...(b.actions || []).map(a => ({ text: `${a.who} · ${a.t}`, role: 'action', kind: 'act', due: a.due, topic: null, ev: a.ev || [] })));
  return all;
}

function scene(b) {
  const all = b.cols.flatMap(c => items(c.items, c.h, true));
  all.push(...b.topics.flatMap(t => items(t.items, t.t, false)));
  for (const p of b.persons || []) all.push(...p.tasks.map(t => ({ text: `${p.who} · ${t.t}`, role: 'action', kind: 'task', due: t.due, topic: p.who, ev: t.ev || [] })));
  for (const g of b.givens || []) all.push({ text: g.t, role: 'given', kind: 'given', topic: null, ev: g.ev || [] });
  return all;
}

const meetings = [
  { id: 'ES2004a', lang: 'en', boards: { general: general(BOARDS.ami), eng: scene(SB['eng-a']) }, title: BOARDS.ami.title },
  { id: 'ES2004c', lang: 'en', boards: { eng: scene(SB['eng-c']) }, title: SB['eng-c'].title },
  { id: 'R8009_M8026', lang: 'zh', boards: { general: general(BOARDS.ali), team: scene(SB.team) }, title: BOARDS.ali.title },
];
fs.mkdirSync(out, { recursive: true });
for (const m of meetings) {
  const file = path.join(out, `${m.id}.json`);
  const body = { id: m.id, lang: m.lang, title: m.title, source: 'Hand-written ideal board, promo/mockup/ideal-board-1217 (agreed with the owner, 2026-12-17); ev are 0-based turn indices of the case file', boards: m.boards };
  fs.writeFileSync(file, JSON.stringify(body, null, 1) + '\n');
  console.log(file, Object.fromEntries(Object.entries(m.boards).map(([k, v]) => [k, v.length])));
}
