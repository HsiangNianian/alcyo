#!/usr/bin/env python3
"""One inline SVG sprite for the page: the app's own icons (crates/ui/icons: the iPad's, its pens' and the
desktop's, for the opening's two screens and the page's figures), Phosphor's platform logos (MIT) and Apple's
official App Store badge, unmodified, as symbols."""
import pathlib, re
REPO = pathlib.Path(__file__).resolve().parent.parent
ICONS = REPO / 'crates/site-gen/pages/icons'
APP = REPO / 'crates/ui/icons'
# (folder, prefix of the symbol's id, icons): the iPad's as i-<name>, the pens' as i-pen-<name>, the desktop's as i-ui-<name>.
USE = [
    ('ipad', 'i-', ['mic', 'lasso', 'replay', 'export', 'live', 'lock', 'cloud', 'chip', 'pen', 'download', 'waveform', 'transcript', 'check', 'sparkle', 'person-plus', 'circle', 'mark', 'info',
                    'sidebar', 'scene', 'airplay', 'pip', 'save', 'undo', 'redo', 'tidy', 'chevron-left', 'chevron-right', 'plus', 'shrink']),
    ('pen', 'i-pen-', ['hand', 'lasso', 'pen', 'pencil', 'highlighter', 'eraser', 'more']),
    ('.', 'i-ui-', ['panel-left-open', 'rotate-ccw', 'broadcast', 'download', 'float', 'panel-right-close', 'minus', 'plus', 'map', 'chevron-down', 'lasso', 'undo-2', 'redo-2', 'wand-sparkles', 'chevron-left', 'chevron-right']),
]
out = ['<svg width="0" height="0" style="position:absolute" aria-hidden="true">']
for folder, prefix, names in USE:
    for n in names:
        s = (APP / folder / f'{n}.svg').read_text()
        vb = re.search(r'viewBox="([^"]+)"', s).group(1)
        attrs = re.search(r'<svg([^>]*)>', s).group(1)
        keep = ' '.join(f'{k}="{v}"' for k, v in re.findall(r'(fill|stroke|stroke-width|stroke-linecap|stroke-linejoin)="([^"]+)"', attrs))
        keep = keep.replace('"#000"', '"currentColor"').replace('"#000000"', '"currentColor"')
        body = re.sub(r'^.*?<svg[^>]*>|</svg>\s*$', '', s, flags=re.S).replace('"#000"', '"currentColor"')
        out.append(f'<symbol id="{prefix}{n}" viewBox="{vb}"><g {keep}>{body}</g></symbol>')
for n in ['apple-logo', 'windows-logo', 'linux-logo']:
    s = (ICONS / f'{n}.svg').read_text()
    body = re.sub(r'^.*?<svg[^>]*>|</svg>\s*$', '', s, flags=re.S)
    out.append(f'<symbol id="i-{n}" viewBox="0 0 256 256"><g fill="currentColor">{body}</g></symbol>')
# Two the app has no icon for, drawn in the same 1.8 stroke: nobody joining the call, and no cloud needed.
out.append('<symbol id="i-no-guest" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="10" cy="8" r="3.5"/><path d="M3.5 20c.6-3.6 3.2-5.5 6.5-5.5 1.4 0 2.6.3 3.6.9"/><path d="M15.5 15.5l5 5M20.5 15.5l-5 5"/></g></symbol>')
out.append('<symbol id="i-offline" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M7 18h10.5a4 4 0 0 0 .6-7.95A6 6 0 0 0 6.6 9.1 4.5 4.5 0 0 0 7 18z"/><path d="M4 4l16 16"/></g></symbol>')
# The iPad, for the iPad app's status, in the same stroke.
out.append('<symbol id="i-ipad" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4.5" y="2.5" width="15" height="19" rx="2.5"/><path d="M11 18.5h2"/></g></symbol>')
out.append('<symbol id="i-arrow" viewBox="0 0 24 24"><path d="M5 12h14M13 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>')
badge = (ICONS / 'app-store-badge.svg').read_text()
vb = re.search(r'viewBox="([^"]+)"', badge).group(1)
body = re.sub(r'^.*?<svg[^>]*>|</svg>\s*$', '', badge, flags=re.S)
body = re.sub(r'<title>.*?</title>', '', body, flags=re.S)
out.append(f'<symbol id="appstore-badge" viewBox="{vb}">{body}</symbol>')
out.append('</svg>')
(REPO / 'crates/site-gen/pages/figs/sprite.svg.html').write_text(''.join(out))
print('sprite', len(''.join(out)))
