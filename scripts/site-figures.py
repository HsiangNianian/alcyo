#!/usr/bin/env python3
"""Writes the "how it works" page's small figures (the result charts and the privacy matrix) as inline-SVG fragments into crates/site-gen/pages/figs/*.svg.html.

Every figure is plain SVG with classes; the page's CSS colours and animates it, and site-gen inlines them
into the page at build time. Numbers are the measured ones (eval/asr and the board model evaluation)."""
import pathlib

REPO = pathlib.Path(__file__).resolve().parent.parent
OUT = REPO / 'crates/site-gen/pages/figs'


def esc(s):
    return s.replace('&', '&amp;').replace('<', '&lt;').replace('>', '&gt;')


def t(x, y, s, cls, anchor='start'):
    a = '' if anchor == 'start' else f' text-anchor="{anchor}"'
    return f'<text x="{x:g}" y="{y:g}" class="{cls}"{a}>{esc(s)}</text>'


def chart_delay():
    x = lambda s: 16 + s * 200
    S = ['<svg class="chart" viewBox="0 0 320 176" role="img" aria-label="On the AMI meeting, a line arrives 0.72 s after its sentence on average, 1.03 s for nine in ten; without speaker splitting it was 0.31 s and 0.52 s.">']
    for i, (n, a, b) in enumerate([('mean', 0.31, 0.72), ('9 in 10', 0.52, 1.03)]):
        y = 26 + i * 86
        S.append(t(16, y - 6, n, 'cl'))
        S.append(f'<path class="c-mute" d="M{x(0)} {y + 12}H{x(a):.1f}"/>{t(x(a) + 6, y + 16, f"{a:.2f}", "cv2")}')
        S.append(f'<path class="c-acc" d="M{x(0)} {y + 36}H{x(b):.1f}"/>{t(x(b) + 6, y + 40, f"{b:.2f} s", "cv")}')
    S.append('</svg>')
    return ''.join(S)


def chart_people():
    S = ['<svg class="chart" viewBox="0 0 320 150" role="img" aria-label="On the AMI meeting, heard whole, six speakers were found for four people; split where the speaker changes, the right four.">']
    def person(cx, cy, cls):
        return f'<g class="p {cls}"><circle cx="{cx}" cy="{cy}" r="6.5"/><path d="M{cx - 10} {cy + 23}c0-8 4-13 10-13s10 5 10 13"/></g>'
    S.append(t(16, 22, 'heard whole', 'cl'))
    for i in range(6):
        S.append(person(28 + i * 30, 44, 'ghost' if i >= 4 else 'mute'))
    S.append(t(214, 62, '6', 'cv2'))
    S.append(t(16, 100, 'split by speaker', 'cl'))
    for i in range(4):
        S.append(person(28 + i * 30, 122, 'on'))
    S.append(t(154, 140, '4 of 4', 'cv'))
    S.append('</svg>')
    return ''.join(S)


def chart_words():
    x = lambda v: 16 + v * 6.5
    S = ['<svg class="chart" viewBox="0 0 320 176" role="img" aria-label="English word error 13.79% with Parakeet against 18.49% with SenseVoice alone; Japanese character error 5.02% with ReazonSpeech against 9.14%.">']
    for i, (n, a, b, an, bn) in enumerate([('English, word error', 18.49, 13.79, 'SenseVoice', 'Parakeet'), ('Japanese, character error', 9.14, 5.02, 'SenseVoice', 'ReazonSpeech')]):
        y = 26 + i * 86
        S.append(t(16, y - 6, n, 'cl'))
        S.append(f'<path class="c-mute" d="M{x(0)} {y + 12}H{x(a):.1f}"/>{t(x(a) + 6, y + 16, f"{a}%", "cv2")}')
        S.append(f'<path class="c-acc" d="M{x(0)} {y + 36}H{x(b):.1f}"/>{t(x(b) + 6, y + 40, f"{b}% {bn}", "cv")}')
    S.append('</svg>')
    return ''.join(S)


def chart_board():
    y = lambda v: 128 - v * 100
    S = ['<svg class="chart" viewBox="0 0 320 150" role="img" aria-label="Board item F1: Qwen3-4B 0.735 against 0.609 for Qwen3.5-4B on the dev set, 0.46 against 0.17 on a real meeting.">']
    for i, (n, a, b) in enumerate([('dev set', 0.735, 0.609), ('a real meeting', 0.46, 0.17)]):
        x0 = 28 + i * 150
        S.append(f'<rect class="c-accf" x="{x0}" y="{y(a):.1f}" width="44" height="{128 - y(a):.1f}" rx="3"/>{t(x0 + 22, y(a) - 6, f"{a:g}", "cv", "middle")}')
        S.append(f'<rect class="c-mutef" x="{x0 + 52}" y="{y(b):.1f}" width="44" height="{128 - y(b):.1f}" rx="3"/>{t(x0 + 74, y(b) - 6, f"{b:g}", "cv2", "middle")}')
        S.append(t(x0 + 48, 146, n, 'cl', 'middle'))
    S.append('<path class="base" d="M16 128H304"/></svg>')
    return ''.join(S)


# ———————————————————————— where data can go ————————————————————————
def privacy():
    cols = [('This device', 'processed and kept'), ('Your network', 'only while you share'), ('A remote model', 'only if you set one up'), ('Alcyo’s servers', 'no meeting data')]
    rows = [('Audio', 'knnn'), ('Transcript lines', 'kssn'), ('Speaker names', 'kssn'), ('Board', 'kssn'), ('Voiceprints', 'knnn'), ('Model files', 'knnd')]
    W, cx = 900, lambda i: 300 + i * 170
    S = [f'<svg class="fig-priv" viewBox="0 0 {W} 400" role="img" aria-label="Where each kind of data can go: audio and voiceprints stay on the device; lines, speaker names and the board leave only while you share on your network or if you set up a remote model; Alcyo’s servers only send model files.">']
    for i, (c, s) in enumerate(cols):
        S.append(t(cx(i), 26, c, 'ch', 'middle') + t(cx(i), 46, s, 'cs', 'middle'))
    for r, (n, v) in enumerate(rows):
        y = 92 + r * 48
        S.append(f'<path class="grid" d="M0 {y + 24}H{W}"/>' + t(0, y + 6, n, 'rn'))
        for i, k in enumerate(v):
            X = cx(i)
            if k == 'k':
                S.append(f'<circle class="m-k" cx="{X}" cy="{y}" r="9"/>')
            elif k == 's':
                S.append(f'<circle class="m-s" cx="{X}" cy="{y}" r="9"/><path class="m-sh" d="M{X} {y - 9}a9 9 0 0 1 0 18z"/>')
            elif k == 'd':
                S.append(f'<path class="m-d" d="M{X} {y - 10}v17M{X - 6} {y + 1}l6 7 6-7"/>')
            else:
                S.append(f'<path class="m-n" d="M{X - 9} {y}h18"/>')
    ly = 386
    S.append(f'<circle class="m-k" cx="8" cy="{ly - 4}" r="6"/>{t(22, ly, "yes", "cs")}'
             f'<circle class="m-s" cx="80" cy="{ly - 4}" r="6"/><path class="m-sh" d="M80 {ly - 10}a6 6 0 0 1 0 12z"/>{t(94, ly, "only when you turn it on", "cs")}'
             f'<path class="m-n" d="M290 {ly - 4}h14"/>{t(312, ly, "never", "cs")}<path class="m-d" d="M384 {ly - 12}v11M380 {ly - 5}l4 5 4-5"/>{t(396, ly, "download only", "cs")}')
    S.append('</svg>')
    return ''.join(S)


for name, svg in [('c-delay', chart_delay()), ('c-people', chart_people()), ('c-words', chart_words()), ('c-board', chart_board()), ('privacy', privacy())]:
    (OUT / f'{name}.svg.html').write_text(svg + '\n')
print('figures written to', OUT)
