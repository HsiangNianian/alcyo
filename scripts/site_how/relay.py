#!/usr/bin/env python3
"""The "Relay" figure for the home page's "How it works": one sentence travels a red line through six stops, with
three helpers as branch lines. Also the facts both figures share (DETAIL), the icon sprite and the page base the
figure was designed on. scripts/site-how.py takes the figure, its CSS and its script from here.

The animation is one clock: JS sets --t (seconds) on the figure; CSS turns --t into every state with clamp().
Without JS or with reduced motion, --t sits at the end of the story, so the figure is complete and static.
"""
import math, pathlib

HERE = pathlib.Path(__file__).resolve().parent.parent

FONTS = """@font-face { font-family: 'Alcyo Display'; src: url('fonts/alcyo-display-black.woff2') format('woff2'); font-weight: 900; font-display: swap; }
@font-face { font-family: 'Alcyo Display'; src: url('fonts/alcyo-display-italic.woff2') format('woff2'); font-weight: 400; font-style: italic; font-display: swap; }
@font-face { font-family: 'DM Sans'; src: url('fonts/dm-sans-latin-wght-normal.woff2') format('woff2-variations'); font-weight: 100 1000; font-display: swap; }
@font-face { font-family: 'JetBrains Mono'; src: url('fonts/jetbrains-mono-latin-wght-normal.woff2') format('woff2-variations'); font-weight: 100 800; font-display: swap; }
@font-face { font-family: 'Excalifont'; src: url('fonts/excalifont-latin.woff2') format('woff2'); font-display: swap; }"""

# The site's tokens (alcyo-site-report site.css) plus the transcript badge colours p0/p1/p2.
BASE = """:root {
  --bg: #f5f3ee; --card: #fff; --soft: #eeebe4; --ink: #141210; --ink2: #4d4741; --ink3: #6f675f; --line: #e3ded6; --line2: #d6d0c7;
  --red: #dc4420; --red2: #b53716; --red-soft: #f8e3dc; --green: #1f9d63; --blue: #1971c2;
  --p0b: #fcd7ea; --p0i: #a61e4d; --p0: #d6336c; --p1b: #d6e6ff; --p1i: #1c4f9c; --p1: #1971c2; --p2b: #d4f5e7; --p2i: #1f7a45; --p2: #1f9d63;
  --display: 'Alcyo Display', Georgia, serif; --sans: 'DM Sans', system-ui, -apple-system, 'Segoe UI', sans-serif;
  --mono: 'JetBrains Mono', ui-monospace, 'SF Mono', Menlo, monospace; --hand: 'Excalifont', 'Comic Sans MS', cursive;
  --ease: cubic-bezier(.2, .8, .2, 1); --out: cubic-bezier(.16, 1, .3, 1);
  --shadow: 0 1px 2px rgb(20 18 16 / .05), 0 18px 40px -24px rgb(20 18 16 / .28);
  color-scheme: light;
}
* { box-sizing: border-box; margin: 0; padding: 0; }
html { background: var(--bg); -webkit-text-size-adjust: 100%; }
body { background: var(--bg); color: var(--ink); font: 400 17px/1.6 var(--sans); -webkit-font-smoothing: antialiased; overflow-x: hidden; }
.wrap { max-width: 1240px; margin: 0 auto; padding: 0 32px; }
:focus-visible { outline: 2px solid var(--red); outline-offset: 3px; border-radius: 6px; }
.ic { width: 18px; height: 18px; flex: none; }
.demo-bar { display: flex; gap: 16px; align-items: baseline; padding: 22px 0 0; font: 500 12.5px var(--mono); color: var(--ink3); }
.demo-bar a { color: var(--ink2); }
.sec { padding: 72px 0 96px; }
.sec-head { margin-bottom: 44px; max-width: 900px; }
.display { font-family: var(--display); font-weight: 900; letter-spacing: -.024em; line-height: 1.0; }
.display span, .display em { display: block; }
.display em { font-style: italic; font-weight: 400; color: var(--red); letter-spacing: -.016em; }
h2.display { font-size: clamp(40px, 4.8vw, 72px); }
.lede { margin-top: 18px; color: var(--ink2); font-size: 17px; max-width: 40em; }
.sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
@media (max-width: 760px) { .wrap { padding: 0 16px; } .sec { padding: 40px 0 64px; } .sec-head { margin-bottom: 28px; } }
"""

# Phosphor-style icons in the site sprite's hand (24 grid, 1.8 stroke).
ICONS = {
    'mic': '<rect x="9" y="3" width="6" height="11.5" rx="3"/><path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3"/>',
    'cut': '<circle cx="6.5" cy="17.5" r="2.5"/><circle cx="6.5" cy="6.5" r="2.5"/><path d="M8.6 8 20 17M8.6 16 20 7"/>',
    'users': '<circle cx="9" cy="8.5" r="3.3"/><path d="M3 19.5c.7-3.1 3.1-5 6-5s5.3 1.9 6 5"/><path d="M15.2 5.6a3.3 3.3 0 0 1 0 5.8M17.6 14.8c1.7.6 3 2.4 3.4 4.7"/>',
    'text': '<path d="M4 6h16M4 10.5h11M4 15h16M4 19.5h7"/>',
    'card': '<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="9" cy="11" r="2.2"/><path d="M5.8 16.5c.6-1.6 1.8-2.5 3.2-2.5s2.6.9 3.2 2.5M14.5 10h4M14.5 13.5h3"/>',
    'board': '<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M8 21l2-4M16 21l-2-4M7 12.5c2-3 3.5-3 5 0s3 3 5-1"/>',
    'captions': '<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 12.5h4M13.5 12.5H17M7 15.5h6"/>',
    'print': '<path d="M7.5 19.5c-1.5-2-2.3-4.5-2.3-7.5a6.8 6.8 0 0 1 11-5.3M18.3 9.5c.3.8.5 1.6.5 2.5 0 2.6-.4 5-1.2 7"/><path d="M9.5 20c-.9-2.2-1.3-5-1.3-8a3.8 3.8 0 0 1 7.6 0c0 2.6-.3 5-.9 7.2M12 12c0 3-.4 5.7-1.1 8"/>',
    'pause': '<path d="M9 6v12M15 6v12"/>',
    'play': '<path d="M8 5.5v13l10-6.5z"/>',
}

def sprite(names):
    out = ['<svg width="0" height="0" style="position:absolute" aria-hidden="true">']
    for n in names:
        out.append(f'<symbol id="h-{n}" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.8" '
                   f'stroke-linecap="round" stroke-linejoin="round">{ICONS[n]}</g></symbol>')
    out.append('</svg>')
    return ''.join(out)

def ic(n, cls='ic'):
    return f'<svg class="{cls}" aria-hidden="true"><use href="#h-{n}"/></svg>'

def wave(n, x0, step, mid, amp, seed=0.0, gap=None):
    """Bars of a speech waveform: deterministic, speech-like envelope."""
    bars = []
    for i in range(n):
        x = x0 + i * step
        if gap and gap[0] <= x <= gap[1]:
            continue
        env = 0.35 + 0.65 * abs(math.sin(i * 0.37 + seed)) * (0.6 + 0.4 * math.sin(i * 1.7 + seed * 2))
        h = max(1.5, amp * env)
        bars.append((round(x, 1), round(mid - h, 1), round(mid + h, 1), i))
    return bars

# ----------------------------------------------------------------------------------------------------------------
# Facts, in the words the site uses. Each block: id, title, one-line "say", paragraph, stats [(value, label)].
DETAIL = {
    'listen': ('Listen', 'Your mic, the computer’s sound, or both.',
               'Alcyo hears the microphone, the sound your computer plays, or both at once; on iPad, the microphone. '
               'The audio is read in short windows and never leaves the device.',
               [('16 kHz', 'mono audio'), ('32 ms', 'listening window')]),
    'cut': ('Cut into sentences', 'A short pause ends each sentence.',
            'Silero VAD hears where speech starts and stops. A pause of 0.45 s closes the sentence; a long one is cut '
            'softly after 4 s and never runs past 10 s.',
            [('0.45 s', 'pause that ends a sentence'), ('10 s', 'longest sentence')]),
    'captions': ('Live captions', 'A grey draft while someone is still talking.',
                 'While someone talks, a grey draft follows along: streamed for Chinese, and for English and Japanese '
                 'read again as the sentence grows, showing only what two readings agree on. The finished line '
                 'replaces it; drafts are never saved.',
                 [('≈0.8 s', 'to the first draft, Chinese'), ('≈1.1 s', 'English')]),
    'split': ('Split by speaker', 'Cut where one voice hands over.',
              'A sentence waits until the speaker track covers its end, then is cut wherever one person stops and '
              'another goes on. Voices that overlap are never cut apart: the other one is kept as “also speaking”.',
              [('8', 'voices tracked at once'), ('0.25 s', 'shortest piece kept')]),
    'who': ('Who’s speaking', 'Sortformer marks every voice, every 80 ms.',
            'Sortformer (Nemotron-3-Diarization) runs beside everything else and marks which of eight speaker slots '
            'is talking, a frame every 80 ms. Long silences are left out.',
            [('8', 'speaker slots'), ('80 ms', 'a frame')]),
    'read': ('Read the words', 'The language is found, then read again.',
             'SenseVoice hears every piece first and tells which language it is. English is read again by Parakeet, '
             'Japanese by ReazonSpeech. On a Mac or an iPad, Apple’s own on-device recognizer can do it instead.',
             [('5', 'languages SenseVoice hears'), ('2', 'readers made for one language')]),
    'name': ('Name the speaker', 'Each line gets a person, and a colour.',
             'CAM++ takes a voiceprint of every piece 0.8 s or longer. The line is named after someone you saved when '
             'the voice matches, else after a voice heard earlier in the meeting; a new speaker needs 1.5 s of speech.',
             [('0.72 s', 'from the end of speech to the line'), ('8', 'voices told apart'), ('1.5 s', 'before a new speaker')]),
    'people': ('People you saved', 'Read aloud once; be known by name.',
               'Read aloud for about 15 s and Alcyo keeps a voiceprint, on this device only. A voice is that person '
               'at a match of 0.55 or more (0.52 if you ticked them as present), and only when it leads the next '
               'voice by 0.06.',
               [('≈15 s', 'of reading to enrol'), ('0.55', 'match that names them')]),
    'draw': ('Draw', 'Each line becomes handwriting.',
             'Every finished line goes to Qwen3-4B, running on your device with llama.cpp, or to a remote model you '
             'choose, which gets text only. It answers with board commands; strokes are laid out, then written in '
             'order. Your pen and lasso work alongside: circle, then say it. Your ink stays put.',
             [('Qwen3-4B', 'on the device'), ('Text', 'all a remote model sees')]),
}

def more(key, cls='more', tag='h4'):
    t, say, p, stats = DETAIL[key]
    st = ''.join(f'<div><dt>{v}</dt><dd>{l}</dd></div>' for v, l in stats)
    return f'<div class="{cls}" data-d="{key}"><{tag}>{t}</{tag}><p>{p}</p><dl class="stats">{st}</dl></div>'


# ================================================================================================================
# Direction A: "Relay". Space runs left to right: six stops on one red line, three helpers as branch lines.
# A sentence travels as a red token; a grey draft races ahead on the caption line; each stop plays its vignette.

A_STAGES = [  # id, icon, title, say, window [a, b] in story seconds
    ('listen', 'mic', 'Listen', 0.4, 2.8),
    ('cut', 'cut', 'Sentences', 3.2, 4.1),
    ('split', 'users', 'Speakers', 4.5, 5.4),
    ('read', 'text', 'Words', 5.8, 6.7),
    ('name', 'card', 'A named line', 7.1, 8.1),
    ('draw', 'board', 'The board', 8.5, 10.6),
]
A_LANES = {'cut': 'captions', 'split': 'who', 'name': 'people'}  # where each helper's details live on a phone
A_CYCLE = 12.4

def vig_listen():
    bars = ''.join(f'<path d="M{x} {y1}V{y2}" style="--j:{i % 7}"/>' for x, y1, y2, i in wave(27, 14, 5.4, 46, 26, 0.4))
    return f'<g class="wv">{bars}</g>'

def vig_cut():
    b = wave(27, 14, 5.4, 46, 22, 0.4)
    first = ''.join(f'<path d="M{x} {y1}V{y2}"/>' for x, y1, y2, i in b if x < 104)
    second = ''.join(f'<path d="M{x} {y1}V{y2}"/>' for x, y1, y2, i in b if x > 124)
    return (f'<rect class="sent" x="8" y="14" width="98" height="64" rx="8"/>'
            f'<g class="wv">{first}</g><g class="wv next">{second}</g>'
            f'<path class="cutl" d="M115 10V82" pathLength="1"/>'
            f'<text class="vt gap" x="115" y="91" text-anchor="middle">0.45 s</text>')

def vig_split():
    rows = ''.join(f'<text class="vt" x="10" y="{y + 4}">{c}</text><path class="trk" d="M26 {y}H158"/>'
                   for c, y in (('A', 22), ('B', 46), ('C', 70)))
    return (rows + '<path class="sb p0" d="M26 22H150" pathLength="1"/>'
            '<path class="sb p1 late" d="M98 46H124" pathLength="1"/>'
            '<path class="ov" d="M98 32V58M124 32V58"/>'
            '<text class="vt ovt" x="111" y="86" text-anchor="middle">overlap kept</text>')

def vig_read():
    words = [('Let’s', 8, 46), ('ship', 46, 46), ('the', 80, 46), ('beta', 8, 70), ('on', 46, 70), ('Friday.', 68, 70)]
    w = ''.join(f'<text class="wd" x="{x}" y="{y}" style="--w:{i}">{s}</text>' for i, (s, x, y) in enumerate(words))
    return (f'<text class="vt" x="8" y="16">English</text><path class="arr" d="M58 12.5h16m-4-3.5 4 3.5-4 3.5"/>'
            f'<text class="vt" x="80" y="16">Parakeet</text>{w}')

def vig_name():
    sq = ''.join(f'<rect class="vp" x="{8 + i * 9.4:.1f}" y="8" width="7.4" height="7.4" rx="1.5" style="--w:{i};--o:{0.35 + 0.65 * abs(math.sin(i * 1.3)):.2f}"/>' for i in range(8))
    dw = ['Let’s', 'ship', 'the', 'beta…']
    draft = ''.join(f'<tspan style="--at:{1.5 + i * 0.38:.2f}">{s} </tspan>' for i, s in enumerate(dw))
    return (f'<g class="vpr">{sq}<text class="vt" x="86" y="15">voiceprint</text></g>'
            f'<g class="draft"><circle class="q" cx="17" cy="38" r="9"/><text class="vt" x="17" y="41.5" text-anchor="middle">?</text>'
            f'<text class="dt" x="32" y="42">{draft}</text></g>'
            f'<g class="final"><circle class="who0" cx="17" cy="38" r="9"/><text class="whot" x="17" y="41.5" text-anchor="middle">M</text>'
            f'<text class="nm" x="32" y="42.5">Mia</text>'
            f'<text class="ln" x="8" y="64">Let’s ship the beta</text><text class="ln" x="8" y="82">on Friday.</text></g>')

def vig_draw():
    return ('<rect class="bd" x="4" y="4" width="160" height="84" rx="8"/>'
            '<g class="hw"><text class="h1" x="18" y="40" style="--a:0;--b:.3">Beta</text>'
            '<path class="ink" d="M72 33c8 .4 17 .2 26-.6m-6-4.5 6.2 4.4-6 4.6" pathLength="1" style="--a:.3;--b:.45"/>'
            '<text class="h1" x="106" y="40" style="--a:.45;--b:.65">Fri</text>'
            '<path class="ink red" d="M139 23c-7-6-22-7-31-2-8 5-8 13-1 17 8 5 24 4 31-1 6-5 4-11-2-15" pathLength="1" style="--a:.65;--b:.82"/>'
            '<text class="h2" x="18" y="74" style="--a:.82;--b:1">ship it!</text></g>'
            '<clipPath id="a-cl0"><rect x="14" y="14" height="34" style="--a:0;--b:.3" class="clr"/></clipPath>')

A_VIG = {'listen': vig_listen, 'cut': vig_cut, 'split': vig_split, 'read': vig_read, 'name': vig_name, 'draw': vig_draw}

def a_rail():
    """The line, its stops and the three branch lines. viewBox 1200 wide: stop i sits at x = 100 + 200 i."""
    xs = [100 + 200 * i for i in range(6)]
    y = 44
    nodes = ''.join(f'<g class="nd" data-n="{i}"><circle class="nh" cx="{x}" cy="{y}" r="15"/><circle class="nc" cx="{x}" cy="{y}" r="7"/></g>'
                    for i, x in enumerate(xs))
    cap = f'M{xs[1]} {y}C{xs[1]} 16 {xs[1] + 10} 14 {xs[1] + 40} 14H{xs[4] - 40}C{xs[4] - 10} 14 {xs[4]} 16 {xs[4]} {y}'
    who = f'M{xs[0]} {y}V{y + 34}Q{xs[0]} {y + 50} {xs[0] + 16} {y + 50}H{xs[2] - 16}Q{xs[2]} {y + 50} {xs[2]} {y + 34}V{y}'
    ppl = f'M{xs[3]} {y}V{y + 34}Q{xs[3]} {y + 50} {xs[3] + 16} {y + 50}H{xs[4] - 16}Q{xs[4]} {y + 50} {xs[4]} {y + 34}V{y}'
    def lab(x, yy, text, key, w):
        return (f'<g class="lane-l" data-d="{key}" tabindex="0" role="button" aria-label="{DETAIL[key][0]}: details">'
                f'<text x="{x}" y="{yy + 4.5}" text-anchor="middle">{text}</text></g>')
    return (f'<svg class="rail" viewBox="0 0 1200 120" aria-hidden="false" role="group" aria-label="The line a sentence travels">'
            f'<path class="lane cap" data-d="captions" d="{cap}"/>'
            f'<path class="lane flow cap" data-d="captions" d="{cap}"/>'
            f'<path class="lane who" data-d="who" d="{who}"/><path class="lane flow who" data-d="who" d="{who}"/>'
            f'<path class="lane ppl" data-d="people" d="{ppl}"/><path class="lane flow ppl" data-d="people" d="{ppl}"/>'
            f'<path class="line base" d="M56 {y}H1150"/><path class="line prog" d="M56 {y}H1150" pathLength="1"/>'
            f'<path class="line cap-end" d="M1150 {y - 8}v16"/>{nodes}'
            f'<g class="ghost" transform="translate({xs[4]} {y})"><circle r="6"/></g>'
            f'<g class="tok" transform="translate({xs[5]} {y})"><circle class="tg" r="16"/><circle class="tc" r="8"/></g>'
            + lab(600, 14, 'Live captions · a grey draft', 'captions', 196)
            + lab(300, y + 50, 'Who’s speaking · Sortformer', 'who', 214)
            + lab(800, y + 50, 'Voiceprint &amp; People', 'people', 168)
            + '</svg>')

A_CSS = r"""
.relay { --t: 10.6; position: relative; border-radius: 26px; background: var(--card); border: 1px solid var(--line); padding: 30px 28px 26px; box-shadow: var(--shadow); }
.stops { list-style: none; display: grid; grid-template-columns: repeat(6, minmax(0, 1fr)); }
.stop { position: relative; padding: 0 10px; cursor: pointer; text-align: center; transition: opacity .35s var(--ease); }
.stop-b { all: unset; box-sizing: border-box; display: flex; flex-direction: column; align-items: center; width: 100%; cursor: pointer; border-radius: 14px; padding: 4px 4px 0; }
.stop-b:focus-visible { outline: 2px solid var(--red); outline-offset: 4px; }
.ico { display: grid; place-items: center; width: 42px; height: 42px; border-radius: 13px; background: var(--bg); border: 1px solid var(--line); color: var(--ink);
  transition: background .35s var(--ease), color .35s var(--ease), border-color .35s, transform .45s var(--out), box-shadow .35s; }
.ico .ic { width: 21px; height: 21px; }
.stop .num { font: 900 13px var(--display); color: var(--red); margin-top: 12px; }
.stop .nm { font: 600 16px/1.25 var(--sans); letter-spacing: -.01em; margin-top: 2px; }
.stop .say { font-size: 13.5px; line-height: 1.4; color: var(--ink2); margin-top: 4px; min-height: 2.8em; text-wrap: balance; }
.vig { margin: 14px auto 0; width: 100%; max-width: 172px; aspect-ratio: 168 / 92; border-radius: 14px; background: #faf9f6; border: 1px solid var(--line);
  transition: border-color .35s, background .35s, box-shadow .35s, transform .45s var(--out); }
.vig svg { display: block; width: 100%; height: 100%; overflow: visible; }
.stop.on .ico { background: var(--red); color: #fff; border-color: var(--red); transform: translateY(-3px); box-shadow: 0 10px 20px -10px rgb(220 68 32 / .7); }
.stop.on .vig { border-color: rgb(220 68 32 / .45); background: #fff; box-shadow: 0 14px 30px -20px rgb(220 68 32 / .55); transform: translateY(-2px); }
.stop.done .ico { border-color: rgb(220 68 32 / .35); color: var(--red2); }

/* Vignettes: every state is a function of --k (this stop's progress, 0..1) or --t (story time). */
.vig { --k: 1; }
.vt { font: 500 10.5px var(--mono); fill: var(--ink3); }
.wv path { stroke: var(--ink); stroke-width: 2.6; stroke-linecap: round; transform-box: fill-box; transform-origin: center; }
.stop.on .wv path { animation: talk .9s ease-in-out infinite alternate; animation-delay: calc(var(--j) * -.13s); }
@keyframes talk { from { transform: scaleY(.35); } to { transform: scaleY(1.08); } }
.wv.next path { stroke: var(--line2); }
.sent { fill: var(--red-soft); transform-box: fill-box; transform-origin: left; transform: scaleX(clamp(0, var(--k) * 1.6, 1)); }
.cutl { stroke: var(--red); stroke-width: 2; stroke-dasharray: .045 .03; fill: none; transform-box: fill-box; transform-origin: top; transform: scaleY(clamp(0, var(--k) * 2 - .5, 1)); }
.gap { fill: var(--red2); opacity: clamp(0, var(--k) * 3 - 1.6, 1); }
.trk { stroke: var(--soft); stroke-width: 9; stroke-linecap: round; }
.sb { stroke-width: 9; stroke-linecap: round; fill: none; stroke-dasharray: 1 1; stroke-dashoffset: calc(1 - clamp(0, var(--k) * 1.3, 1)); }
.sb.p0 { stroke: var(--p0); } .sb.p1 { stroke: var(--p1); }
.sb.late { stroke-dashoffset: calc(1 - clamp(0, var(--k) * 4 - 2, 1)); }
.ov { stroke: var(--ink3); stroke-width: 1; stroke-dasharray: 2 2.5; opacity: clamp(0, var(--k) * 4 - 2.6, 1); }
.ovt { opacity: clamp(0, var(--k) * 4 - 2.6, 1); }
.arr { fill: none; stroke: var(--ink3); stroke-width: 1.3; stroke-linecap: round; stroke-linejoin: round; }
.wd { font: 600 15px var(--sans); fill: var(--ink); opacity: clamp(0, var(--k) * 7 - var(--w), 1); }
.vpr rect { fill: var(--p0); opacity: calc(var(--o) * clamp(0, var(--k) * 10 - var(--w), 1)); }
.vpr .vt { opacity: clamp(0, var(--k) * 4, 1); }
.draft { opacity: calc(1 - clamp(0, var(--k) * 4 - 1.6, 1)); }
.draft tspan { opacity: clamp(0, (var(--t) - var(--at)) * 6, 1); }
.dt { font: italic 400 13.5px var(--sans); fill: #9d958c; }
.q { fill: none; stroke: var(--line2); stroke-width: 1.4; stroke-dasharray: 3 2.5; }
.final { opacity: clamp(0, var(--k) * 4 - 1.6, 1); }
.who0 { fill: var(--p0b); } .whot { font: 700 10.5px var(--sans); fill: var(--p0i); }
.final .nm { font: 600 13.5px var(--sans); fill: var(--p0i); }
.ln { font: 500 13.5px var(--sans); fill: var(--ink); }
.bd { fill: #fff; stroke: var(--line2); stroke-width: 1; }
.hw text { font-family: var(--hand); fill: var(--ink); clip-path: inset(-4px calc((1 - clamp(0, (var(--k) - var(--a)) / (var(--b) - var(--a)), 1)) * 100%) -6px -4px); }
.hw .h1 { font-size: 24px; } .hw .h2 { font-size: 17px; fill: var(--blue); }
.ink { fill: none; stroke: var(--ink); stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; stroke-dasharray: 1 1;
  stroke-dashoffset: calc(1 - clamp(0, (var(--k) - var(--a)) / (var(--b) - var(--a)), 1)); opacity: clamp(0, (var(--k) - var(--a)) * 60, 1); }
.ink.red { stroke: var(--red); stroke-width: 1.8; }

/* The line: red, with a lighter run ahead of the token; the branches are thin and grey until they carry something. */
.rail { display: block; width: 100%; height: auto; margin-top: 6px; overflow: visible; }
.line { fill: none; stroke-linecap: round; stroke-width: 3; }
.line.base { stroke: rgb(220 68 32 / .22); }
.line.prog { stroke: var(--red); stroke-dasharray: 1 1; stroke-dashoffset: calc(1 - var(--x, 1)); }
.line.cap-end { stroke: var(--red); }
.nc { fill: #fff; stroke: var(--red); stroke-width: 3; transition: fill .3s, r .3s var(--out); }
.nh { fill: var(--red); opacity: 0; transition: opacity .35s; }
.nd.done .nc, .nd.on .nc { fill: var(--red); }
.nd.on .nh { opacity: .14; }
.lane { fill: none; stroke: var(--line2); stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; transition: stroke .35s, opacity .35s; }
.lane.cap { stroke-dasharray: 5 6; }
.lane.flow { stroke: var(--ink2); stroke-dasharray: 2 14; stroke-width: 3; opacity: 0; }
.lane.flow.cap { stroke: #a39a90; }
.relay .lane.flow.live { opacity: 1; animation: flow 1s linear infinite; }
@keyframes flow { to { stroke-dashoffset: -16; } }
.lane-l { cursor: pointer; outline: none; }
.lane-l text { font: 500 12.5px var(--sans); fill: var(--ink2); paint-order: stroke; stroke: var(--card); stroke-width: 8px; stroke-linejoin: round; transition: fill .3s; }
.lane-l:hover text, .lane-l.lit text { fill: var(--ink); }
.lane-l:focus-visible text { fill: var(--red); text-decoration: underline; }
.ghost circle { fill: #fff; stroke: #a39a90; stroke-width: 2; stroke-dasharray: 3 2; }
.ghost { opacity: 0; }
.tok .tc { fill: var(--red); }
.tok .tg { fill: var(--red); opacity: .16; animation: halo 1.6s var(--ease) infinite; transform-box: fill-box; transform-origin: center; }
@keyframes halo { 0% { transform: scale(.6); opacity: .3; } 100% { transform: scale(1.5); opacity: 0; } }

/* Focus: one stop (or branch) lit, the rest stepped back. */
.relay.pick .stop:not(.pk) { opacity: .42; }
.relay.pick .lane:not(.pk) { opacity: .35; }
.lane.pk:not(.flow) { stroke: var(--ink3); }

/* The panel: the details of what is lit. Fixed height, so nothing below moves. */
.panel { position: relative; margin-top: 16px; border-top: 1px solid var(--line); padding: 22px 0 44px; }
.panel-in { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 8px 44px; align-items: start; min-height: 142px; animation: swap .25s var(--out); }
.panel h4 { font: 900 27px/1.1 var(--display); letter-spacing: -.015em; }
.panel p { grid-column: 1; color: var(--ink2); font-size: 15.5px; line-height: 1.55; max-width: 42em; }
.panel .stats { grid-column: 2; grid-row: 1 / 3; display: flex; gap: 32px; padding-top: 4px; }
.stats dt { font: 900 32px/1 var(--display); letter-spacing: -.02em; color: var(--ink); white-space: nowrap; }
.stats dd { font-size: 12.5px; line-height: 1.35; color: var(--ink3); margin-top: 7px; max-width: 9.5em; }
@keyframes swap { from { opacity: .45; transform: translateY(4px); } }
.ctl { position: absolute; right: 0; bottom: 0; display: inline-flex; align-items: center; gap: 8px; height: 32px; padding: 0 12px 0 10px; border-radius: 999px; border: 1px solid var(--line2);
  background: #fff; font: 500 12.5px var(--sans); color: var(--ink2); cursor: pointer; }
.ctl:hover { border-color: var(--ink3); color: var(--ink); } .ctl .ic { width: 14px; height: 14px; }
.ctl .play, .relay.paused .ctl .pause { display: none; } .relay.paused .ctl .play { display: block; }
.hint { position: absolute; left: 0; bottom: 6px; font-size: 12.5px; color: var(--ink3); }
.foot { margin-top: 18px; font-size: 13px; color: var(--ink3); text-align: right; }

/* Without JS everything is shown at once, in place. */
html:not(.js) .panel, html:not(.js) .ctl { display: none; }
.stop .more { text-align: left; margin-top: 14px; font-size: 13.5px; color: var(--ink2); line-height: 1.5; }
.stop .more h4 { font: 600 13.5px var(--sans); color: var(--ink); margin-bottom: 2px; }
.stop .more .stats { display: flex; flex-wrap: wrap; gap: 6px 16px; margin-top: 8px; }
.stop .more .stats dt { font-size: 20px; } .stop .more .stats dd { font-size: 11.5px; margin-top: 2px; }
.js .stop .more { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; margin: 0; }

/* Phones: the line runs down the left; each stop carries its own details and the branch that feeds it. */
@media (max-width: 860px) {
  .relay { padding: 22px 16px 18px; border-radius: 20px; }
  .rail, .panel, .hint { display: none; }
  .stops { grid-template-columns: minmax(0, 1fr); gap: 0; position: relative; }
  .stops::before { content: ''; position: absolute; left: 21px; top: 20px; bottom: 30px; width: 3px; border-radius: 2px; background: rgb(220 68 32 / .22); }
  .stop { display: grid; grid-template-columns: 42px minmax(0, 1fr); column-gap: 16px; text-align: left; padding: 0 0 26px; }
  .stop-b { display: contents; }
  .ico { grid-row: 1 / 4; align-self: start; position: relative; z-index: 1; }
  .stop .num { display: none; }
  .stop .nm { grid-column: 2; margin-top: 0; font-size: 17px; }
  .stop .say { grid-column: 2; min-height: 0; }
  .vig { grid-column: 2; margin: 12px 0 0; max-width: 260px; }
  .js .stop .more, .stop .more { grid-column: 2; position: static; width: auto; height: auto; clip-path: none; white-space: normal; overflow: visible; }
  .stop .more.lane { margin-top: 12px; padding: 12px 14px; border-radius: 12px; border: 1px dashed var(--line2); background: #faf9f6; }
  .ctl { position: static; margin: 4px 0 0 58px; }
  .relay.pick .stop:not(.pk) { opacity: 1; }
  .js .stop .more p { display: none; }
  .js .stop.open .more p { display: block; animation: swap .4s var(--out); }
  .js .stop .more h4::after { content: ' +'; color: var(--red); }
  .js .stop.open .more h4::after { content: ' −'; }
  .vig { max-width: 240px; }
  .foot { text-align: left; }
}
@media (prefers-reduced-motion: reduce) {
  .stop.on .wv path, .tok .tg, .relay .lane.flow.live { animation: none; }
  .ctl { display: none; }
}
"""

A_JS = r"""
(() => {
  const fig = document.querySelector('[data-relay]');
  const D = JSON.parse(fig.querySelector('script[type="application/json"]').textContent);
  const stops = [...fig.querySelectorAll('.stop')], nodes = [...fig.querySelectorAll('.nd')];
  const vigs = stops.map(s => s.querySelector('.vig'));
  const tok = fig.querySelector('.tok'), ghost = fig.querySelector('.ghost'), capPath = fig.querySelector('.lane.cap');
  const lanes = [...fig.querySelectorAll('.lane')], labels = [...fig.querySelectorAll('.lane-l')];
  const panel = fig.querySelector('.panel-in'), btn = fig.querySelector('.ctl');
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const X = i => 100 + 200 * i, cl = v => Math.max(0, Math.min(1, v));
  const ease = v => v < .5 ? 2 * v * v : 1 - (-2 * v + 2) ** 2 / 2;
  const capLen = capPath.getTotalLength();
  let t = D.end, playing = !still.matches, seen = false, pick = null, shown = null, last = 0;

  // Where the token is at story time t: on a stop during its window, gliding between windows.
  function tokenX(t) {
    const S = D.stages;
    if (t <= S[0][1]) return X(0) - 40 * (1 - cl(t / S[0][1]));
    for (let i = 0; i < S.length; i++) {
      if (t <= S[i][2]) return X(i);
      if (i + 1 < S.length && t < S[i + 1][1]) return X(i) + 200 * ease((t - S[i][2]) / (S[i + 1][1] - S[i][2]));
    }
    return X(S.length - 1);
  }
  function active(t) { let a = -1; D.stages.forEach((s, i) => { if (t >= s[1] - .25) a = i; }); return a; }

  function show(key) {
    if (key === shown) return; shown = key;
    const src = fig.querySelector(`.stop .more[data-d="${key}"]`);
    panel.innerHTML = src ? src.innerHTML : '';
    panel.style.animation = 'none'; panel.offsetWidth; panel.style.animation = '';
  }

  function draw() {
    fig.style.setProperty('--t', t.toFixed(3));
    const x = tokenX(t), a = active(t);
    tok.setAttribute('transform', `translate(${x.toFixed(1)} 44)`);
    fig.style.setProperty('--x', cl((x - 56) / 1094).toFixed(4));
    stops.forEach((s, i) => {
      const [, A, B] = D.stages[i];
      vigs[i].style.setProperty('--k', cl((t - A) / (B - A)).toFixed(3));
      const on = i === a && t < D.stages[i][2] + .3, done = t > B;
      s.classList.toggle('on', on); s.classList.toggle('done', done && !on);
      nodes[i].classList.toggle('on', on); nodes[i].classList.toggle('done', done || on);
    });
    // The grey draft runs ahead on the caption line while the sentence is still being spoken.
    const g = cl((t - D.ghost[0]) / (D.ghost[1] - D.ghost[0]));
    const p = capPath.getPointAtLength(ease(g) * capLen);
    ghost.setAttribute('transform', `translate(${p.x.toFixed(1)} ${p.y.toFixed(1)})`);
    ghost.style.opacity = t > D.ghost[0] && t < D.stages[4][1] + .4 ? 1 : 0;
    for (const l of lanes) {
      const w = D.lanes[l.dataset.d];
      l.classList.toggle('live', l.classList.contains('flow') && t > w[0] && t < w[1]);
    }
    if (!pick) show(a < 0 ? D.stages[0][0] : D.stages[a][0]);
  }

  function frame(now) {
    const dt = Math.min(.05, (now - last) / 1000); last = now;
    if (playing && seen && !pick) { t += dt; if (t > D.cycle) t = 0; draw(); }
    requestAnimationFrame(frame);
  }

  // Pointing at a stop moves the sentence there and holds it; leaving lets it run on.
  function choose(key, el) {
    pick = key; fig.classList.add('pick');
    stops.forEach(s => s.classList.toggle('pk', s.dataset.d === key || s.dataset.lane === key));
    lanes.forEach(l => l.classList.toggle('pk', l.dataset.d === key));
    labels.forEach(l => l.classList.toggle('lit', l.dataset.d === key));
    const i = D.stages.findIndex(s => s[0] === key);
    if (i >= 0) t = D.stages[i][2] - .02; else t = D.lanes[key][2];
    shown = null; show(key); draw();
  }
  function release() { pick = null; fig.classList.remove('pick'); fig.querySelectorAll('.pk,.lit').forEach(e => e.classList.remove('pk', 'lit')); }
  for (const s of stops) {
    s.addEventListener('pointerenter', e => e.pointerType === 'mouse' && choose(s.dataset.d));
    s.addEventListener('pointerleave', e => e.pointerType === 'mouse' && release());
    const b = s.querySelector('.stop-b');
    b.addEventListener('focus', () => choose(s.dataset.d)); b.addEventListener('blur', release);
    s.addEventListener('click', () => {
      if (matchMedia('(max-width: 860px)').matches) { const o = s.classList.toggle('open'); b.setAttribute('aria-expanded', String(o)); }
      else choose(s.dataset.d);
    });
  }
  for (const l of labels) {
    l.addEventListener('pointerenter', () => choose(l.dataset.d)); l.addEventListener('pointerleave', release);
    l.addEventListener('focus', () => choose(l.dataset.d)); l.addEventListener('blur', release);
    l.addEventListener('keydown', e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); choose(l.dataset.d); } });
  }
  btn.addEventListener('click', () => { playing = !playing; fig.classList.toggle('paused', !playing); btn.setAttribute('aria-pressed', String(!playing)); btn.querySelector('span').textContent = playing ? 'Pause' : 'Play'; });

  new IntersectionObserver(es => { seen = es[0].isIntersecting; }, { threshold: .25 }).observe(fig);
  document.addEventListener('visibilitychange', () => { if (document.hidden) seen = false; });
  if (still.matches) { playing = false; fig.classList.add('paused'); } else t = 0;
  draw(); requestAnimationFrame(n => { last = n; frame(n); });
  window.relay = { seek(v) { t = v; draw(); }, pause() { playing = false; } };  // for screenshots
})();
"""

def build_a():
    items = []
    for i, (key, icon, title, a, b) in enumerate(A_STAGES):
        lane = A_LANES.get(key)
        lane_attr = f' data-lane="{lane}"' if lane else ''
        svg = f'<svg viewBox="0 0 168 92">{A_VIG[key]()}</svg>'
        if key == 'draw':  # clip rects unused in the CSS version; keep markup lean
            svg = svg.replace('<clipPath id="a-cl0"><rect x="14" y="14" height="34" style="--a:0;--b:.3" class="clr"/></clipPath>', '')
        items.append(
            f'<li class="stop" data-d="{key}"{lane_attr}>'
            f'<button class="stop-b" type="button" aria-label="{i + 1}. {title}: show details">'
            f'<span class="ico">{ic(icon)}</span><span class="num">{i + 1}</span>'
            f'<span class="nm">{title}</span><span class="say">{DETAIL[key][1]}</span></button>'
            f'<div class="vig" aria-hidden="true">{svg}</div>'
            + more(key) + (more(lane, 'more lane') if lane else '') + '</li>')
    data = {
        'cycle': A_CYCLE, 'end': A_STAGES[-1][4],
        'stages': [[k, a, b] for k, _, _, a, b in A_STAGES],
        'ghost': [1.2, 2.6],
        # [from, to, story time to show when picked] for each branch line
        'lanes': {'captions': [1.1, 7.4, 2.6], 'who': [0.4, 5.4, 4.6], 'people': [6.6, 8.1, 8.05]},
    }
    import json
    html = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Alcyo · How it works · A: Relay</title>
<script>document.documentElement.classList.add('js')</script>
<style>
{FONTS}
{BASE}{A_CSS}</style>
</head>
<body>
{sprite(['mic', 'cut', 'users', 'text', 'card', 'board', 'pause', 'play'])}
<div class="wrap demo-bar"><a href="index.html">← both directions</a><span>A · Relay: one sentence travels the line</span></div>
<section class="sec how" id="how">
  <div class="wrap">
    <div class="sec-head">
      <h2 class="display"><span>Hear, understand, draw.</span><em>All on your device.</em></h2>
      <p class="lede">Follow one sentence from the room to the board. Point at any stop to see what happens there.</p>
    </div>
    <figure class="relay" data-relay aria-label="How Alcyo works: a sentence is heard, cut at a pause, split by speaker, read, named and drawn, all on your device.">
      <script type="application/json">{json.dumps(data, separators=(',', ':'))}</script>
      <ol class="stops">{''.join(items)}</ol>
      {a_rail()}
      <div class="panel"><div class="panel-in" aria-hidden="true"></div>
        <span class="hint">Point at a stop or a branch to hold it there.</span>
        <button class="ctl" type="button" aria-pressed="false">{ic('pause', 'ic pause')}{ic('play', 'ic play')}<span>Pause</span></button>
      </div>
    </figure>
    <p class="foot">Everything runs on your device. Audio never leaves it; a remote model is optional and gets text only.</p>
  </div>
</section>
<script>{A_JS}</script>
</body>
</html>
"""
    (HERE / 'a.html').write_text(html)


if __name__ == '__main__':
    build_a()
    import sys; sys.path.insert(0, str(pathlib.Path(__file__).parent))
    if (pathlib.Path(__file__).parent / 'b_gen.py').exists():
        import b_gen; b_gen.build_b()
