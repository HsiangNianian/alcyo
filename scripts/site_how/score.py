"""The "Score" figure for the home page's "How it works": time runs left to right, one sentence, 0 to 6 s, with a playhead.
Above, what you see (the transcript and the board); below, what runs underneath, one row per part.
Every state is a function of --t, the playhead's time in seconds, set by JS (or the range input) on the figure.
"""
import json, math
from relay import FONTS, BASE, sprite, ic, wave, DETAIL, HERE

T = 6.0  # seconds on the axis
SPEECH = (0.2, 3.0)          # Mia speaks (illustration)
OVER = (1.9, 2.3)            # Leo, under her: kept as "also speaking" (needs >= 0.32 s)
CUT = 3.45                   # +0.45 s pause ends the sentence (FACTS: crates/audio/src/lib.rs:85)
LINE = 3.72                  # line lands 0.72 s after speech (eval/asr/README.md, mean on AMI)
DRAFTS = [1.1, 1.43, 1.79, 2.24, 2.8]  # first draft ≈1.1 s (en); re-read every ≥1/3 s and ≥25 % more speech
BOARD = (3.9, 5.6)

ROWS = [  # key, icon, title, by (model), seek-to time when picked
    ('listen', 'mic', 'Speech', 'microphone · 16 kHz', 1.6),
    ('cut', 'cut', 'Sentences', 'Silero VAD', CUT + .02),
    ('who', 'users', 'Who’s speaking', 'Sortformer', 2.2),
    ('captions', 'captions', 'Live captions', 'Zipformer · SenseVoice', 2.5),
    ('read', 'text', 'Words', 'SenseVoice → Parakeet', LINE + .15),
    ('name', 'card', 'Name', 'CAM++ · your People', LINE + .15),
    ('draw', 'board', 'Board', 'Qwen3-4B · llama.cpp', 5.2),
]

STORY = [  # time, text: the narration under the score
    (0.0, 'Mia starts talking. Silero VAD marks speech, and Sortformer lights her slot, a frame every 80 ms.'),
    (1.1, 'A grey draft appears about 1.1 s in (0.8 s in Chinese) and grows as she goes on.'),
    (1.9, 'Leo says something under her. Overlap is never cut apart: he is kept as “also speaking”.'),
    (2.35, 'The draft keeps up: it is read again whenever there is a quarter more speech.'),
    (3.0, 'She stops. A pause of 0.45 s ends the sentence.'),
    (CUT, 'SenseVoice hears English and Parakeet reads it again; CAM++ knows the voice as Mia.'),
    (LINE, 'The line lands 0.72 s after she stopped, and replaces the draft.'),
    (BOARD[0], 'Qwen3-4B, on the device, answers with board commands. The board writes it out.'),
]

def pct(s):
    return f'{s / T * 100:.3f}%'

def seg(a, b, cls, inner='', extra=''):
    return f'<div class="sg {cls}" style="--a:{a};--b:{b}"{extra}>{inner}</div>'

def row_track(key):
    if key == 'listen':
        bars = wave(64, 4, 9.2, 20, 15, 1.1)
        mia = ''.join(f'<path d="M{x} {y1}V{y2}"/>' for x, y1, y2, i in bars)
        leo = ''.join(f'<path d="M{x} {y1 + 6}V{y2 - 6}"/>' for x, y1, y2, i in wave(5, 4, 9.2, 20, 12, 2.3))
        svg = lambda c: (f'<svg class="wvs {c}" viewBox="0 0 600 40" preserveAspectRatio="none"><g class="m">{mia}</g></svg>')
        lsvg = f'<svg class="wvs" viewBox="0 0 48 40" preserveAspectRatio="none"><g class="l">{leo}</g></svg>'
        return (seg(*SPEECH, 'wvw ahead', svg('')) + seg(*SPEECH, 'wvw rv', svg(''))
                + seg(*OVER, 'wvw lw ahead', lsvg) + seg(*OVER, 'wvw lw rv', lsvg)
                + f'<span class="tag rv-o" style="--at:{SPEECH[0]};left:{pct(SPEECH[0])}">Mia</span>'
                + f'<span class="tag lt rv-o" style="--at:{OVER[0]};left:{pct(OVER[0])}">Leo</span>')
    if key == 'cut':
        return (seg(*SPEECH, 'sp ahead') + seg(*SPEECH, 'sp rv')
                + seg(SPEECH[1], CUT, 'pause rv', '<span>0.45 s</span>')
                + f'<span class="cutm rv-o" style="--at:{CUT};left:{pct(CUT)}"></span>')
    if key == 'who':
        return ('<div class="slots"><span class="sl">A</span><span class="sl">B</span></div>'
                + seg(*SPEECH, 'sb s0 ahead') + seg(*SPEECH, 'sb s0 rv')
                + seg(*OVER, 'sb s1 ahead') + seg(*OVER, 'sb s1 rv'))
    if key == 'captions':
        dots = ''.join(f'<span class="dd rv-o" style="--at:{d};left:{pct(d)}"></span>' for d in DRAFTS)
        return (seg(DRAFTS[0], LINE, 'dl ahead') + seg(DRAFTS[0], LINE, 'dl rv') + dots
                + f'<span class="tag gr rv-o" style="--at:{LINE};left:{pct(LINE)}">replaced</span>')
    if key == 'read':
        return seg(CUT, LINE, 'blk rv', '', ' ') + f'<span class="res rv-o" style="--at:{LINE};left:{pct(LINE)}">“Let’s ship the beta on Friday.”</span>'
    if key == 'name':
        return (seg(CUT, LINE, 'blk p rv')
                + f'<span class="res rv-o" style="--at:{LINE};left:{pct(LINE)}"><i class="who p0">M</i>Mia</span>')
    if key == 'draw':
        return seg(LINE, T, 'blk d rv', '<span>board commands, then strokes</span>')
    return ''

def b_detail(key):
    t, say, p, stats = DETAIL[key]
    if key == 'name':
        p = p + ' Someone you saved, from about 15 s read aloud, is named at a match of 0.55 or more (0.52 if ticked as present).'
        stats = [('0.72 s', 'from the end of speech to the line'), ('0.55', 'match that names a saved person'), ('8', 'voices told apart')]
    st = ''.join(f'<div><dt>{v}</dt><dd>{l}</dd></div>' for v, l in stats)
    return f'<div class="more" data-d="{key}"><h4>{t}</h4><p>{p}</p><dl class="stats">{st}</dl></div>'

def screen():
    dw = ['Let’s', 'ship', 'the', 'beta', 'on Friday']
    draft = ''.join(f'<span style="--at:{DRAFTS[i]}">{w} </span>' for i, w in enumerate(dw))
    tx = (f'<div class="win tx"><div class="bar"><i class="rec"></i>Transcript<span class="clock"><b class="tread">6.0</b> s</span></div><div class="lines">'
          f'<div class="ln old"><i class="who p1">L</i><div><b class="n1">Leo</b><p>Is the beta ready for Friday?</p></div></div>'
          f'<div class="ln cur"><div class="draft"><i class="who q"></i><div><b>&#8203;</b><p>{draft}</p></div></div>'
          f'<div class="final"><i class="who p0">M</i><div><b class="n0">Mia</b><p>Let’s ship the beta on Friday.</p><small>also speaking: Leo</small></div></div></div>'
          f'</div></div>')
    bd = ('<div class="win bw"><div class="bar"><svg class="ic" aria-hidden="true"><use href="#h-board"/></svg>Board</div>'
          '<svg class="bsvg" viewBox="0 0 300 150" aria-hidden="true">'
          '<text class="h0" x="22" y="42">Beta ready?</text>'
          '<path class="ul" d="M22 52c40 2 90 1 128-1"/>'
          '<g class="hw"><text class="h1" x="40" y="98" style="--a:0;--b:.3">Beta</text>'
          '<path class="ink" d="M108 90c11 .5 23 .3 35-.8m-8-5.5 8 5.5-8 5.7" pathLength="1" style="--a:.3;--b:.45"/>'
          '<text class="h1" x="152" y="98" style="--a:.45;--b:.68">Friday</text>'
          '<path class="ink red" d="M232 76c-12-8-50-9-70-3-17 5-18 18-4 24 16 7 56 6 73-1 13-6 11-15 0-20" pathLength="1" style="--a:.68;--b:.86"/>'
          '<text class="h2" x="40" y="132" style="--a:.86;--b:1">ship it!</text></g></svg></div>')
    return f'<div class="screen">{tx}{bd}</div>'

def build_b():
    rows = []
    for key, icon, title, by, seek in ROWS:
        rows.append(
            f'<div class="row" data-d="{key}">'
            f'<button class="lab" type="button" aria-label="{title}, {by}: details">'
            f'<span class="ico">{ic(icon)}</span><span class="tt"><b>{title}</b><small>{by}</small></span></button>'
            f'<div class="trk" aria-hidden="true">{row_track(key)}</div>{b_detail(key)}</div>')
    ticks = ''.join(f'<span class="tk" style="left:{pct(s)}">{s} s</span>' for s in range(0, int(T) + 1))
    flags = (f'<span class="fl" style="left:{pct(DRAFTS[0])};--at:{DRAFTS[0]}">first draft</span>'
             f'<span class="fl r" style="left:{pct(CUT)};--at:{CUT}">pause ends it</span>'
             f'<span class="br" style="left:{pct(SPEECH[1])};width:{(LINE - SPEECH[1]) / T * 100:.3f}%;--at:{LINE}"><b>0.72 s</b></span>')
    story = ''.join(f'<li data-at="{a}">{s}</li>' for a, s in STORY)
    data = {'T': T, 'hold': 1.6, 'speed': .55, 'end': T, 'seek': {k: s for k, _, _, _, s in ROWS}}
    html = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Alcyo · How it works · B: Score</title>
<script>document.documentElement.classList.add('js')</script>
<style>
{FONTS}
{BASE}{B_CSS}</style>
</head>
<body>
{sprite(['mic', 'cut', 'users', 'text', 'card', 'board', 'captions', 'pause', 'play'])}
<div class="wrap demo-bar"><a href="index.html">← both directions</a><span>B · Score: one sentence against the clock</span></div>
<section class="sec how" id="how">
  <div class="wrap">
    <div class="sec-head">
      <h2 class="display"><span>Hear, understand, draw.</span><em>All on your device.</em></h2>
      <p class="lede">One sentence, second by second: what you see on top, what runs underneath. Drag the time, or point at a row.</p>
    </div>
    <figure class="score" data-score aria-label="One sentence through Alcyo, over six seconds: a grey draft while Mia speaks, the line 0.72 s after she stops, then the board draws.">
      <script type="application/json">{json.dumps(data, separators=(',', ':'))}</script>
      {screen()}
      <div class="under">
        <div class="axis">
          <div class="ctlw"><button class="ctl" type="button" aria-pressed="false">{ic('pause', 'ic pause')}{ic('play', 'ic play')}<span>Pause</span></button><span class="slow">slowed down</span></div>
          <div class="ax">{ticks}{flags}<input class="scrub" type="range" min="0" max="{T}" step="0.01" value="{T}" aria-label="Time in the sentence, seconds" aria-valuetext="6.0 seconds"></div>
        </div>
        <div class="rows">{''.join(rows)}<div class="phw" aria-hidden="true"><span class="ph"></span></div></div>
      </div>
      <div class="panel"><ol class="story">{story}</ol><div class="pick-in" aria-hidden="true"></div></div>
    </figure>
    <p class="foot">Everything runs on your device. Audio never leaves it; a remote model is optional and gets text only.</p>
  </div>
</section>
<script>{B_JS}</script>
</body>
</html>
"""
    (HERE / 'b.html').write_text(html)


B_CSS = r"""
.score { --t: 6; --lw: 214px; position: relative; border-radius: 26px; background: var(--card); border: 1px solid var(--line); padding: 26px 28px 24px; box-shadow: var(--shadow); }
.rv-o { opacity: clamp(0, (var(--t) - var(--at)) * 8, 1); }

/* On screen: the transcript and the board, as the app shows them. */
.screen { display: grid; grid-template-columns: minmax(0, 1.08fr) minmax(0, 1fr); gap: 16px; }
.win { border-radius: 16px; border: 1px solid var(--line); background: #fdfcfa; overflow: hidden; }
.win .bar { display: flex; align-items: center; gap: 9px; height: 38px; padding: 0 14px; border-bottom: 1px solid var(--line); font: 600 13px var(--sans); color: var(--ink2); background: #fff; }
.win .bar .ic { width: 16px; height: 16px; }
.rec { width: 8px; height: 8px; border-radius: 50%; background: #e03131; box-shadow: 0 0 0 3px rgb(224 49 49 / .15); }
.clock { margin-left: auto; font: 500 12px var(--mono); color: var(--ink3); } .clock b { font-weight: 600; color: var(--red); }
.lines { padding: 16px 16px 14px; display: grid; gap: 14px; height: 168px; align-content: start; }
.ln { display: flex; gap: 11px; align-items: flex-start; }
.ln p { font-size: 15.5px; line-height: 1.4; } .ln b { display: block; font: 600 13px var(--sans); }
.ln small { display: block; font: italic 400 12.5px var(--sans); color: var(--ink3); margin-top: 2px; }
.n0 { color: var(--p0i); } .n1 { color: var(--p1i); }
.who { display: inline-grid; place-items: center; width: 24px; height: 24px; border-radius: 50%; font: 700 11px/1 var(--sans); font-style: normal; flex: none; margin-top: 1px; }
.who.p0 { background: var(--p0b); color: var(--p0i); } .who.p1 { background: var(--p1b); color: var(--p1i); }
.who.q { border: 1.4px dashed var(--line2); color: var(--ink3); }
.ln.old { opacity: .7; }
.ln.cur { display: grid; } .ln.cur > div { grid-area: 1 / 1; display: flex; gap: 11px; }
.draft { opacity: calc(1 - clamp(0, (var(--t) - 3.66) * 14, 1)); }
.draft p { color: #9d958c; font-style: italic; } .draft b { color: var(--ink3); }
.draft span { opacity: clamp(0, (var(--t) - var(--at)) * 8, 1); }
.final { opacity: clamp(0, (var(--t) - 3.74) * 10, 1); transform: translateY(calc((1 - clamp(0, (var(--t) - 3.74) * 8, 1)) * 6px)); }
.bw .bsvg { display: block; width: 100%; height: 168px; }
.bw { --k: clamp(0, (var(--t) - 3.9) / 1.7, 1); background-image: radial-gradient(circle, #e7e2da 1px, transparent 1.2px); background-size: 18px 18px; }
.bw .bar { background: #fff; }
.bsvg text { font-family: var(--hand); fill: var(--ink); }
.h0 { font-size: 24px; } .ul { fill: none; stroke: var(--ink); stroke-width: 1.6; stroke-linecap: round; }
.hw text { clip-path: inset(-6px calc((1 - clamp(0, (var(--k) - var(--a)) / (var(--b) - var(--a)), 1)) * 100%) -8px -6px); }
.hw .h1 { font-size: 30px; } .hw .h2 { font-size: 21px; fill: var(--blue); }
.ink { fill: none; stroke: var(--ink); stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; stroke-dasharray: 1 1;
  stroke-dashoffset: calc(1 - clamp(0, (var(--k) - var(--a)) / (var(--b) - var(--a)), 1)); opacity: clamp(0, (var(--k) - var(--a)) * 60, 1); }
.ink.red { stroke: var(--red); stroke-width: 2; }

/* Underneath: one row per part, on one time axis. */
.under { margin-top: 22px; position: relative; }
.axis { display: grid; grid-template-columns: var(--lw) minmax(0, 1fr); align-items: end; height: 66px; }
.ctlw { display: flex; align-items: center; gap: 10px; padding-bottom: 2px; }
.ctl { display: inline-flex; align-items: center; gap: 7px; height: 30px; padding: 0 12px 0 10px; border-radius: 999px; border: 1px solid var(--line2); background: #fff; font: 500 12.5px var(--sans); color: var(--ink2); cursor: pointer; }
.ctl:hover { border-color: var(--ink3); color: var(--ink); } .ctl .ic { width: 13px; height: 13px; }
.ctl .play, .score.paused .ctl .pause { display: none; } .score.paused .ctl .play { display: block; }
.slow { font-size: 12px; color: var(--ink3); }
.ax { position: relative; height: 100%; margin: 0 14px; border-bottom: 1px solid var(--line2); }
.tk { position: absolute; bottom: 4px; transform: translateX(-50%); white-space: nowrap; font: 500 11px var(--mono); color: var(--ink3); }
.tk::after { content: ''; position: absolute; left: 50%; bottom: -5px; height: 5px; border-left: 1px solid var(--line2); }
.fl { position: absolute; top: 0; z-index: 1; transform: translateX(-50%); font: 600 12px var(--sans); color: var(--ink2); white-space: nowrap; padding: 2px 8px; border-radius: 999px; background: var(--bg);
  opacity: calc(.35 + .65 * clamp(0, (var(--t) - var(--at)) * 8, 1)); }
.fl.r { color: var(--red2); background: var(--red-soft); }
.br { position: absolute; bottom: 21px; height: 9px; border: 1.5px solid var(--red); border-top: 0; border-radius: 0 0 3px 3px; opacity: clamp(0, (var(--t) - var(--at)) * 8, 1); }
.br b { position: absolute; left: 100%; top: -3px; margin-left: 6px; font: 700 12px var(--mono); color: var(--red); white-space: nowrap; }
.scrub { position: absolute; inset: auto -8px -10px; width: calc(100% + 16px); height: 24px; margin: 0; opacity: 0; cursor: ew-resize; z-index: 3; }
.scrub:focus-visible + * , .scrub:focus-visible { opacity: 0; }
.score:has(.scrub:focus-visible) .ph { box-shadow: 0 0 0 4px rgb(220 68 32 / .2); }

.rows { position: relative; }
.row { display: grid; grid-template-columns: var(--lw) minmax(0, 1fr); align-items: center; min-height: 50px; border-bottom: 1px solid #f0ece6; transition: opacity .3s var(--ease), background .3s; }
.row:last-of-type { border-bottom: 0; }
.lab { all: unset; box-sizing: border-box; display: flex; align-items: center; gap: 11px; padding: 6px 8px 6px 0; cursor: pointer; border-radius: 10px; }
.lab:focus-visible { outline: 2px solid var(--red); outline-offset: 2px; }
.lab .ico { display: grid; place-items: center; width: 32px; height: 32px; border-radius: 10px; background: var(--bg); border: 1px solid var(--line); flex: none; transition: background .3s, color .3s, border-color .3s; }
.lab .ico .ic { width: 17px; height: 17px; }
.tt b { display: block; font: 600 14.5px/1.2 var(--sans); } .tt small { display: block; font-size: 12px; color: var(--ink3); line-height: 1.3; }
.row.on .ico { background: var(--red); border-color: var(--red); color: #fff; }
.trk { position: relative; height: 36px; margin: 0 14px; }
.sg { position: absolute; top: 0; bottom: 0; left: calc(var(--a) / 6 * 100%); width: calc((var(--b) - var(--a)) / 6 * 100%); }
.sg.rv { --p: clamp(0, (var(--t) - var(--a)) / (var(--b) - var(--a)), 1); clip-path: inset(-20px calc((1 - var(--p)) * 100% - var(--p) * 40px) -20px -2px); }
.sg.ahead { opacity: .16; }
.wvs { display: block; width: 100%; height: 100%; }
.wvs path { stroke-width: 3; stroke-linecap: round; vector-effect: non-scaling-stroke; }
.wvs .m { stroke: var(--p0); } .wvs .l { stroke: var(--p1); }
.wvw.lw { top: 8px; bottom: 8px; mix-blend-mode: multiply; }
.tag { position: absolute; top: -3px; font: 600 11.5px var(--sans); color: var(--p0i); transform: translateX(-2px); background: #fff; padding: 0 4px; border-radius: 4px; }
.tag.lt { color: var(--p1i); top: auto; bottom: -5px; } .tag.gr { color: var(--ink3); font-weight: 500; font-style: italic; top: 10px; margin-left: 8px; }
.sp { top: 11px; bottom: 11px; border-radius: 7px; background: var(--ink); }
.pause { top: 11px; bottom: 11px; background: repeating-linear-gradient(135deg, var(--red-soft) 0 4px, #fff 4px 7px); border-radius: 4px; border: 1px solid rgb(220 68 32 / .3); }
.pause span { position: absolute; top: 100%; left: 50%; transform: translateX(-50%); font: 600 11px var(--mono); color: var(--red2); white-space: nowrap; }
.cutm { position: absolute; top: 2px; bottom: 2px; border-left: 2px dashed var(--red); }
.slots { position: absolute; left: -14px; top: 0; bottom: 0; display: grid; align-content: space-around; font: 500 9.5px var(--mono); color: var(--ink3); width: 10px; }
.sb { height: 9px; border-radius: 5px; background-image: repeating-linear-gradient(90deg, currentColor 0 calc(100% / var(--n, 35) - 1.5px), transparent 0 calc(100% / var(--n, 35))); }
.sb.s0 { top: 7px; bottom: auto; color: var(--p0); } .sb.s1 { top: auto; bottom: 7px; color: var(--p1); --n: 5; }
.dl { top: 17px; height: 0; border-top: 2px dashed #b9b0a7; }
.dd { position: absolute; top: 12px; width: 12px; height: 12px; margin-left: -6px; border-radius: 50%; background: #fff; border: 2px solid #9d958c; }
.blk { top: 8px; bottom: 8px; border-radius: 6px; background: var(--ink); }
.blk.p { background: var(--p0); }
.blk.d { background: linear-gradient(90deg, var(--red) 0%, rgb(220 68 32 / .55) 55%, rgb(220 68 32 / 0) 100%); border-radius: 6px 0 0 6px; }
.blk.d span { position: absolute; left: 12px; top: 50%; transform: translateY(-50%); font: 600 12px var(--sans); color: #fff; white-space: nowrap; }
.res { position: absolute; top: 50%; transform: translateY(-50%); margin-left: 10px; font: 500 13.5px var(--sans); white-space: nowrap; display: inline-flex; gap: 7px; align-items: center; }
.res .who { width: 22px; height: 22px; margin: 0; }
.row[data-d=name] .res { font-weight: 600; color: var(--p0i); }
.phw { position: absolute; top: -66px; bottom: 0; left: calc(var(--lw) + 14px); right: 14px; pointer-events: none; }
.ph { position: absolute; top: 54px; bottom: -4px; left: calc(var(--t) / 6 * 100%); width: 2px; margin-left: -1px; background: var(--red); border-radius: 1px; }
.ph::before { content: ''; position: absolute; top: -6px; left: 50%; width: 12px; height: 12px; margin-left: -6px; border-radius: 50%; background: var(--red); box-shadow: 0 0 0 4px rgb(220 68 32 / .18); }

/* A picked row: the rest step back, the panel shows its details. */
.score.pick .row:not(.pk) { opacity: .38; }
.score.pick .row.pk { background: linear-gradient(90deg, #faf9f6, transparent); }

.panel { margin-top: 14px; border-top: 1px solid var(--line); padding-top: 20px; min-height: 150px; position: relative; }
.story { list-style: none; counter-reset: s; display: grid; gap: 6px; color: var(--ink2); font-size: 15px; }
.story li::before { counter-increment: s; content: counter(s); font: 900 14px var(--display); color: var(--red); margin-right: 10px; }
.js .story { display: block; }
.js .story li { display: none; font: 400 italic clamp(20px, 2vw, 25px)/1.35 var(--display); color: var(--ink); max-width: 34em; text-wrap: balance; }
.js .story li::before { content: none; }
.js .story li.cur { display: block; animation: swap .5s var(--out); }
.score.pick .story { display: none; }
.pick-in { display: none; grid-template-columns: minmax(0, 1fr) auto; gap: 6px 44px; align-items: start; animation: swap .45s var(--out); }
.score.pick .pick-in { display: grid; }
.pick-in h4 { font: 900 25px/1.1 var(--display); letter-spacing: -.015em; }
.pick-in p { grid-column: 1; color: var(--ink2); font-size: 15px; line-height: 1.55; max-width: 44em; }
.stats { display: flex; gap: 30px; }
.pick-in .stats { grid-column: 2; grid-row: 1 / 3; padding-top: 2px; }
.stats dt { font: 900 30px/1 var(--display); letter-spacing: -.02em; white-space: nowrap; }
.stats dd { font-size: 12.5px; line-height: 1.35; color: var(--ink3); margin-top: 6px; max-width: 9.5em; }
@keyframes swap { from { opacity: .45; transform: translateY(4px); } }
.row .more { grid-column: 1 / -1; font-size: 14px; color: var(--ink2); padding: 4px 0 14px 43px; }
.row .more h4 { display: none; } .row .more .stats { margin-top: 6px; } .row .more .stats dt { font-size: 20px; }
.js .row .more { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; padding: 0; }
html:not(.js) .ctlw { visibility: hidden; } html:not(.js) .scrub { display: none; }
.foot { margin-top: 18px; font-size: 13px; color: var(--ink3); text-align: right; }

@media (max-width: 860px) {
  .score { padding: 16px 14px 18px; border-radius: 20px; --lw: 0px; }
  .screen { grid-template-columns: minmax(0, 1fr); gap: 10px; }
  .lines { height: 150px; padding: 12px; gap: 10px; } .ln p { font-size: 14.5px; }
  .bw .bsvg { height: 132px; }
  .axis { grid-template-columns: minmax(0, 1fr); height: auto; }
  .ctlw { padding: 0 0 12px; }
  .ax { height: 62px; margin: 0 12px; }
  .fl { font-size: 11px; padding: 2px 6px; } .fl:first-of-type { transform: translateX(-30%); }
  .row { grid-template-columns: minmax(0, 1fr); padding: 8px 0 2px; }
  .lab .ico { width: 26px; height: 26px; border-radius: 8px; } .lab .ico .ic { width: 14px; height: 14px; }
  .tt { display: flex; gap: 8px; align-items: baseline; flex-wrap: wrap; } .tt b { font-size: 13.5px; }
  .trk { margin: 2px 12px 0; height: 32px; }
  .phw { top: -62px; left: 12px; right: 12px; }
  .res { font-size: 12px; } .row[data-d=read] .res { left: auto !important; right: 0; top: -12px; transform: none; }
  .row[data-d=name] .res { left: auto !important; right: 0; }
  .blk.d span { display: none; }
  .wvs path { stroke-width: 2; } .br b { display: none; }
  .pause span { font-size: 10px; }
  .slots { display: none; }
  .js .story li { font-size: 19px; }
  .pick-in { grid-template-columns: minmax(0, 1fr); } .pick-in .stats { grid-column: 1; grid-row: auto; margin-top: 8px; }
  .row .more { padding-left: 0; }
  .foot { text-align: left; }
}
@media (prefers-reduced-motion: reduce) { .ctl { display: none; } .slow { display: none; } }
"""

B_JS = r"""
(() => {
  const fig = document.querySelector('[data-score]');
  const D = JSON.parse(fig.querySelector('script[type="application/json"]').textContent);
  const rows = [...fig.querySelectorAll('.row')], story = [...fig.querySelectorAll('.story li')];
  const scrub = fig.querySelector('.scrub'), btn = fig.querySelector('.ctl'), read = fig.querySelector('.tread');
  const pickIn = fig.querySelector('.pick-in');
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  // Which row is busy at time t: lights its icon as the playhead passes.
  const busy = { listen: [.2, 3], cut: [3, 3.6], who: [.2, 3], captions: [1.1, 3.72], read: [3.45, 3.72], name: [3.55, 3.8], draw: [3.72, 6] };
  let t = D.end, playing = !still.matches, seen = false, pick = null, hold = 0, last = 0, dragging = false;

  function draw() {
    fig.style.setProperty('--t', t.toFixed(3));
    scrub.value = t; scrub.setAttribute('aria-valuetext', t.toFixed(1) + ' seconds'); read.textContent = t.toFixed(1);
    rows.forEach(r => { const w = busy[r.dataset.d]; r.classList.toggle('on', t >= w[0] && t <= w[1] + .1); });
    let c = 0; story.forEach((s, i) => { if (t >= +s.dataset.at) c = i; });
    story.forEach((s, i) => s.classList.toggle('cur', i === c));
  }
  function frame(now) {
    const dt = Math.min(.05, (now - last) / 1000); last = now;
    if (playing && seen && !pick && !dragging) {
      if (t >= D.T) { hold += dt; if (hold > D.hold) { t = 0; hold = 0; draw(); } }
      else { t = Math.min(D.T, t + dt * D.speed); draw(); }
    }
    requestAnimationFrame(frame);
  }
  function choose(key) {
    pick = key; fig.classList.add('pick');
    rows.forEach(r => r.classList.toggle('pk', r.dataset.d === key));
    const src = fig.querySelector(`.row .more[data-d="${key}"]`);
    pickIn.innerHTML = src.innerHTML; pickIn.style.animation = 'none'; pickIn.offsetWidth; pickIn.style.animation = '';
    t = D.seek[key]; hold = 0; draw();
  }
  function release() { pick = null; fig.classList.remove('pick'); rows.forEach(r => r.classList.remove('pk')); }
  for (const r of rows) {
    const b = r.querySelector('.lab');
    r.addEventListener('pointerenter', e => e.pointerType === 'mouse' && choose(r.dataset.d));
    r.addEventListener('pointerleave', e => e.pointerType === 'mouse' && release());
    b.addEventListener('focus', () => choose(r.dataset.d)); b.addEventListener('blur', release);
    b.addEventListener('click', () => pick === r.dataset.d && !matchMedia('(hover: hover)').matches ? release() : choose(r.dataset.d));
  }
  scrub.addEventListener('input', () => { t = +scrub.value; hold = 0; draw(); });
  scrub.addEventListener('pointerdown', () => { dragging = true; });
  addEventListener('pointerup', () => { dragging = false; });
  scrub.addEventListener('focus', () => { dragging = true; }); scrub.addEventListener('blur', () => { dragging = false; });
  btn.addEventListener('click', () => { playing = !playing; if (playing && t >= D.T) { t = 0; hold = 0; }
    fig.classList.toggle('paused', !playing); btn.setAttribute('aria-pressed', String(!playing)); btn.querySelector('span').textContent = playing ? 'Pause' : 'Play'; });
  new IntersectionObserver(es => { seen = es[0].isIntersecting; }, { threshold: .25 }).observe(fig);
  document.addEventListener('visibilitychange', () => { if (document.hidden) seen = false; });
  if (still.matches) { playing = false; fig.classList.add('paused'); } else t = 0;
  draw(); requestAnimationFrame(n => { last = n; frame(n); });
  window.score = { seek(v) { t = v; draw(); }, pause() { playing = false; } };
})();
"""
