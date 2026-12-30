(() => {
  const html = document.documentElement;
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const still = html.classList.contains('still');
  const skipMotion = () => still || reduced.matches;
  const ns = 'http://www.w3.org/2000/svg';
  const r1 = n => Math.round(n * 10) / 10;
  const mkSvg = (tag, attrs) => {
    const el = document.createElementNS(ns, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    return el;
  };

  // =========================================================================
  // 1. Site-wide Alcyo "Speech -> Whiteboard Ink" reveal (Home + all subpages)
  // =========================================================================
  (function initSiteInk() {
    if (skipMotion()) return;

    const addPath = (svg, cls, d) => {
      const p = mkSvg('path', { class: `ad-ink ${cls}`, pathLength: '100', d });
      svg.append(p);
      return p;
    };

    const rectRel = (el, hostRect) => {
      if (!el) return null;
      const r = el.getBoundingClientRect();
      if (r.width < 12 || r.height < 12) return null;
      return {
        el,
        x: r.left - hostRect.left,
        y: r.top - hostRect.top,
        w: r.width,
        h: r.height,
        right: r.right - hostRect.left,
        bottom: r.bottom - hostRect.top,
      };
    };

    const textRects = (el) => {
      const out = [];
      try {
        const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
        let node;
        while ((node = walker.nextNode())) {
          if (!node.nodeValue || !node.nodeValue.trim()) continue;
          const rng = document.createRange();
          rng.selectNodeContents(node);
          for (const r of rng.getClientRects()) {
            if (r.width > 6 && r.height > 8) out.push(r);
          }
        }
      } catch {
        return [];
      }
      return out;
    };

    const drawHighlighter = (svg, heading, hostRect) => {
      if (!heading) return null;
      const em = heading.querySelector('em');
      let target = em || heading;
      let rects = textRects(target);
      if (!em && rects.length) {
        const maxBottom = Math.max(...rects.map(r => r.bottom));
        rects = rects.filter(r => Math.abs(r.bottom - maxBottom) < 16);
      }
      let d = '';
      if (rects.length) {
        const x1 = Math.max(-4, Math.min(...rects.map(r => r.left)) - hostRect.left - 4);
        const x2 = Math.min(hostRect.width + 6, Math.max(...rects.map(r => r.right)) - hostRect.left + 6);
        // Use the untransformed .l wrapper for Y so mid-transition slide-up headings never shift the stroke downward.
        const yBox = (target.classList && target.classList.contains('l'))
          ? target.getBoundingClientRect()
          : (target.closest('.l') ? target.closest('.l').getBoundingClientRect() : null);
        const top = yBox ? yBox.top : Math.min(...rects.map(r => r.top));
        const bottom = yBox ? yBox.bottom : Math.max(...rects.map(r => r.bottom));
        const y = top - hostRect.top + (bottom - top) * 0.62;
        if (x2 - x1 >= 14) {
          d = `M${r1(x1)} ${r1(y + 1.4)} Q${r1((x1 + x2) / 2)} ${r1(y - 2.1)} ${r1(x2)} ${r1(y - 0.7)}`;
        }
      }
      if (!d) {
        const hr = rectRel(heading, hostRect);
        if (!hr) return null;
        const x1 = Math.max(0, hr.x - 3);
        const x2 = Math.min(hostRect.width, hr.x + Math.min(hr.w * 0.78, 320));
        const y = hr.y + hr.h * 0.72;
        d = `M${r1(x1)} ${r1(y + 1.4)} Q${r1((x1 + x2) / 2)} ${r1(y - 2)} ${r1(x2)} ${r1(y - 0.6)}`;
      }
      return d ? addPath(svg, 'ad-ink--hl', d) : null;
    };

    const drawUnderline = (svg, heading, hostRect, twoPass) => {
      if (!heading) return null;
      const rects = textRects(heading);
      const lineWrappers = Array.from(heading.querySelectorAll('.l'));
      let x1, x2, y;
      if (rects.length) {
        x1 = Math.max(0, Math.min(...rects.map(r => r.left)) - hostRect.left - 2);
        x2 = Math.min(hostRect.width, Math.max(...rects.map(r => r.right)) - hostRect.left + 3);
        const bottom = lineWrappers.length
          ? Math.max(...lineWrappers.map(el => el.getBoundingClientRect().bottom))
          : Math.max(...rects.map(r => r.bottom));
        y = bottom - hostRect.top - (lineWrappers.length ? 4 : -3);
      } else {
        const hr = rectRel(heading, hostRect);
        if (!hr) return null;
        x1 = Math.max(0, hr.x - 2);
        x2 = Math.min(hostRect.width, hr.x + Math.min(hr.w, 460));
        y = hr.y + hr.h + 3;
      }
      if (x2 - x1 < 24) return null;
      x2 = Math.min(x2, x1 + 520);
      let d = `M${r1(x1)} ${r1(y + 0.9)} Q${r1(x1 + (x2 - x1) * 0.44)} ${r1(y - 3.6)} ${r1(x2)} ${r1(y - 1.1)}`;
      if (twoPass) {
        d += ` M${r1(x1 + 10)} ${r1(y + 5.8)} Q${r1(x1 + (x2 - x1) * 0.56)} ${r1(y + 2.2)} ${r1(x2 - 14)} ${r1(y + 4.7)}`;
      }
      return addPath(svg, 'ad-ink--red', d);
    };

    const drawOpenFrame = (svg, el, hostRect) => {
      const b = rectRel(el, hostRect);
      if (!b || b.w < 28 || b.h < 28) return null;
      const bx = b.x - 6, by = b.y - 6, bw = b.w + 12, bh = b.h + 12;
      const g = Math.min(16, Math.round(Math.min(bw, bh) * 0.18));
      const d = [
        `M${r1(bx + g)} ${r1(by + 1.2)} Q${r1(bx + bw * 0.48)} ${r1(by - 2.8)} ${r1(bx + bw - g - 3)} ${r1(by + 0.6)}`,
        `M${r1(bx + bw + 1.1)} ${r1(by + g + 1)} Q${r1(bx + bw + 3.2)} ${r1(by + bh * 0.5)} ${r1(bx + bw - 0.7)} ${r1(by + bh - g)}`,
        `M${r1(bx + bw - g + 1)} ${r1(by + bh - 0.8)} Q${r1(bx + bw * 0.52)} ${r1(by + bh + 3)} ${r1(bx + g + 3)} ${r1(by + bh + 0.4)}`,
        `M${r1(bx - 1.1)} ${r1(by + bh - g - 1)} Q${r1(bx - 3.2)} ${r1(by + bh * 0.46)} ${r1(bx + 0.7)} ${r1(by + g)}`,
      ].join(' ');
      return addPath(svg, 'ad-ink--charcoal', d);
    };

    const drawStar = (svg, el, hostRect) => {
      const b = rectRel(el, hostRect);
      if (!b || b.w < 24 || b.h < 24) return null;
      const cx = b.x + b.w - 4, cy = b.y - 6, sr = 11.5, rot = -0.18;
      const pts = [0, 2, 4, 1, 3, 0].map(idx => {
        const a = rot - Math.PI / 2 + (idx * 2 * Math.PI) / 5;
        return [r1(cx + Math.cos(a) * sr), r1(cy + Math.sin(a) * sr)];
      });
      const d = `M${pts[0][0]} ${pts[0][1]} ` + pts.slice(1).map(p => `L${p[0]} ${p[1]}`).join(' ');
      return addPath(svg, 'ad-ink--star', d);
    };

    const drawConnector = (svg, heading, targetEl, hostRect) => {
      if (innerWidth < 900 || !heading || !targetEl) return [];
      const tb = rectRel(targetEl, hostRect);
      if (!tb) return [];
      const em = heading.querySelector('em');
      let anchorRight = 0, anchorY = 0;
      const er = em ? Array.from(em.getClientRects()).filter(r => r.width > 12 && r.height > 10) : [];
      if (er.length) {
        const last = er[er.length - 1];
        anchorRight = last.right - hostRect.left;
        anchorY = last.top - hostRect.top + last.height * 0.52;
      } else {
        const hb = rectRel(heading, hostRect);
        if (!hb) return [];
        anchorRight = hb.right;
        anchorY = hb.y + hb.h * 0.55;
      }
      if (tb.x - anchorRight < 44) return [];
      const sx = anchorRight + 16;
      const sy = anchorY - 2;
      const ex = tb.x - 10;
      const ey = Math.max(tb.y + 36, Math.min(tb.y + tb.h * 0.38, sy + 12));
      const span = ex - sx;
      if (span < 28 || Math.abs(ey - sy) > 220) return [];
      const c1x = sx + span * 0.42, c1y = sy - 20;
      const c2x = ex - span * 0.28, c2y = ey - 10;
      const line = addPath(svg, 'ad-ink--charcoal', `M${r1(sx)} ${r1(sy)} C${r1(c1x)} ${r1(c1y)}, ${r1(c2x)} ${r1(c2y)}, ${r1(ex)} ${r1(ey)}`);
      const ang = Math.atan2(ey - c2y, ex - c2x);
      const al = 9.5;
      const head = addPath(svg, 'ad-ink--charcoal',
        `M${r1(ex - al * Math.cos(ang - 0.52))} ${r1(ey - al * Math.sin(ang - 0.52))} L${r1(ex)} ${r1(ey)} L${r1(ex - al * Math.cos(ang + 0.52))} ${r1(ey - al * Math.sin(ang + 0.52))}`);
      return [line, head];
    };

    const drawLasso = (svg, btn, hostRect) => {
      const b = rectRel(btn, hostRect);
      if (!b || b.w < 40 || b.h < 22) return null;
      const lx = b.x - 10, ly = b.y - 6, lw = b.w + 20, lh = b.h + 12;
      const lcx = lx + lw / 2, lcy = ly + lh / 2, rx = lw / 2 + 2;
      const d = `M${r1(lx + 10)} ${r1(lcy + 2)} `
        + `C${r1(lx - 4)} ${r1(ly - 2)}, ${r1(lcx + rx * 0.92)} ${r1(ly - 5)}, ${r1(lx + lw + 3)} ${r1(lcy - 1)} `
        + `C${r1(lx + lw + 5)} ${r1(ly + lh + 4)}, ${r1(lx - 3)} ${r1(ly + lh + 5)}, ${r1(lx + 4)} ${r1(lcy + 2)} `
        + `Q${r1(lx + 8)} ${r1(ly + 1)} ${r1(lx + 24)} ${r1(ly - 1)}`;
      return addPath(svg, 'ad-ink--loop', d);
    };

    const revealEls = (els) => {
      if (!Array.isArray(els)) return;
      for (const el of els) {
        if (el) el.classList.add('ad-inked');
      }
    };

    const uniq = (arr) => Array.from(new Set(arr.filter(Boolean)));

    const animateHost = (host, opts = {}) => {
      const w1Els = uniq(opts.revealW1 || []);
      const w2Els = uniq(opts.revealW2 || []);
      const w3Els = uniq(opts.revealW3 || []);
      const finish = () => {
        if (typeof opts.onDone === 'function') opts.onDone();
      };
      const revealAllNow = () => {
        revealEls(w1Els);
        revealEls(w2Els);
        revealEls(w3Els);
        host?.querySelectorAll('.ad-el').forEach(el => el.classList.add('ad-inked'));
        finish();
      };

      if (!host || skipMotion()) {
        revealAllNow();
        return;
      }
      const hostRect = host.getBoundingClientRect();
      if (hostRect.width < 60 || hostRect.height < 36) {
        revealAllNow();
        return;
      }

      const addedHostPos = getComputedStyle(host).position === 'static';
      if (addedHostPos) host.classList.add('ad-fx-host');
      const isDark = Boolean(host.closest('.privacy') || host.classList.contains('privacy'));

      const svg = mkSvg('svg', {
        class: 'ad-sec-fx' + (isDark ? ' is-dark' : ''),
        viewBox: `0 0 ${Math.round(hostRect.width)} ${Math.round(hostRect.height)}`,
        'aria-hidden': 'true',
      });

      const w1 = [];
      const w2 = [];
      let starPath = null;
      let lassoPath = null;

      if (opts.heading) {
        const hl = drawHighlighter(svg, opts.heading, hostRect);
        const ul = drawUnderline(svg, opts.heading, hostRect, Boolean(opts.twoPass));
        if (hl) w1.push(hl);
        if (ul) w1.push(ul);
      }
      if (opts.connectorTarget && opts.heading) {
        w2.push(...drawConnector(svg, opts.heading, opts.connectorTarget, hostRect));
      }
      if (Array.isArray(opts.frames)) {
        opts.frames.forEach(el => {
          const f = drawOpenFrame(svg, el, hostRect);
          if (f) w2.push(f);
        });
      }
      if (opts.starTarget) {
        starPath = drawStar(svg, opts.starTarget, hostRect);
      }
      if (opts.lassoTarget) {
        lassoPath = drawLasso(svg, opts.lassoTarget, hostRect);
      }

      if (!w1.length && !w2.length && !starPath && !lassoPath) {
        if (addedHostPos) host.classList.remove('ad-fx-host');
        revealAllNow();
        return;
      }

      host.append(svg);

      let cleaned = false;
      const cleanup = () => {
        if (cleaned) return;
        cleaned = true;
        svg.remove();
        if (addedHostPos) host.classList.remove('ad-fx-host');
        revealAllNow();
      };
      const failsafe = setTimeout(cleanup, 2300);

      // Strict draw/circle first -> materialize component & text inside -> dissolve ink.
      setTimeout(() => {
        w1.forEach(p => p.classList.add('is-drawn'));
      }, 20);
      setTimeout(() => {
        revealEls(w1Els);
      }, 270);
      setTimeout(() => {
        w2.forEach(p => p.classList.add('is-drawn'));
      }, 300);
      setTimeout(() => {
        revealEls(w2Els);
        if (starPath) starPath.classList.add('is-drawn');
      }, 580);
      setTimeout(() => {
        if (lassoPath) {
          lassoPath.classList.add('is-drawn');
        } else {
          revealEls(w3Els);
          host.querySelectorAll('.ad-el').forEach(el => el.classList.add('ad-inked'));
        }
      }, 610);
      setTimeout(() => {
        revealEls(w3Els);
        host.querySelectorAll('.ad-el').forEach(el => el.classList.add('ad-inked'));
      }, 880);
      setTimeout(() => {
        svg.classList.add('is-out');
        svg.addEventListener('transitionend', e => {
          if (e.target === svg) {
            clearTimeout(failsafe);
            cleanup();
          }
        });
        setTimeout(() => { clearTimeout(failsafe); cleanup(); }, 480);
      }, 1320);
    };

    const isHome = document.body.classList.contains('page-home');

    // A) Subpage opening entrance (strict draw-first after logo page loader finishes).
    if (!isHome) {
      let draftCleaned = false;
      const clearSubpageDraft = () => {
        if (draftCleaned) return;
        draftCleaned = true;
        html.classList.remove('ad-draft');
        html.classList.add('ad-done');
        document.querySelectorAll('main .ad-inked').forEach(el => el.classList.remove('ad-inked'));
      };
      const outerFailsafe = setTimeout(clearSubpageDraft, 2500);

      const runSubpageHero = () => {
        const main = document.querySelector('main');
        if (!main) {
          clearTimeout(outerFailsafe);
          clearSubpageDraft();
          return;
        }
        const heading = main.querySelector('h1.display, h1');
        if (!heading) {
          clearTimeout(outerFailsafe);
          clearSubpageDraft();
          return;
        }
        const inView = el => {
          if (!el) return false;
          const r = el.getBoundingClientRect();
          return r.width >= 24 && r.height >= 20 && r.top < innerHeight * 1.1 && r.bottom > 0;
        };
        const priceCards = Array.from(main.querySelectorAll('.price-grid .price-card')).filter(inView);
        let frames = [];
        let starTarget = null;
        if (priceCards.length) {
          frames = priceCards;
          starTarget = main.querySelector('.price-card.is-featured') || priceCards[0];
        } else {
          const focal = ['.tbl-scroll', '.relay', '.nf-board', '.demo-stage', 'main.doc > aside']
            .map(sel => main.querySelector(sel))
            .find(inView) || null;
          if (focal) {
            frames = [focal];
            starTarget = focal;
          }
          const firstDocTable = main.querySelector('main.doc > div > section:first-child table');
          if (inView(firstDocTable)) {
            frames.push(firstDocTable);
            if (!starTarget) starTarget = firstDocTable;
          }
        }
        const cta = ['.price-card.is-featured .btn.dark', '.nf-actions .btn.dark', '.cmp-cta .btn.dark', '.btn.dark']
          .map(sel => main.querySelector(sel))
          .find(inView) || null;

        const revealW1 = uniq([
          heading,
          ...Array.from(main.querySelectorAll('.price-lead, .cmp-lede, .cmp-meta, .how-lede, .demo-lede, .nf-badges, .nf-lede, .nf-links')),
        ]);
        const revealW2 = uniq([
          ...frames,
          ...Array.from(main.querySelectorAll('.how-fig:first-of-type, main.doc > aside, main.doc > div > section:first-child, .tbl-scroll')),
        ]);
        const revealW3 = uniq([
          cta,
          ...Array.from(main.querySelectorAll('.nf-actions, .btn.dark')),
        ]);

        animateHost(main, {
          heading,
          frames,
          starTarget,
          lassoTarget: cta,
          revealW1,
          revealW2,
          revealW3,
          twoPass: true,
          onDone: () => {
            clearTimeout(outerFailsafe);
            clearSubpageDraft();
          },
        });
      };

      if (window.__alcyoLoaderDone) requestAnimationFrame(runSubpageHero);
      else {
        let fired = false;
        const go = () => { if (fired) return; fired = true; requestAnimationFrame(runSubpageHero); };
        addEventListener('alcyo:loader-done', go, { once: true });
        setTimeout(go, 950);
      }
    }

    // B) Scroll-triggered draw-first reveal for ALL sections across Home & subpages.
    const targets = isHome
      ? Array.from(document.querySelectorAll('main > section:not(.hero)'))
      : Array.from(document.querySelectorAll('main > section:not(:first-child), main.doc > div > section:not(:first-child), main.cmp-page .sources, main.cmp-page .cmp-cta'));

    if (!targets.length || !('IntersectionObserver' in window)) return;

    const prepared = new Map();
    const doneSet = new Set();

    const finishSection = (sec) => {
      if (doneSet.has(sec)) return;
      doneSet.add(sec);
      sec.classList.remove('ad-sec-wait');
      sec.classList.add('ad-sec-done');
      sec.querySelectorAll('.ad-el').forEach(el => {
        el.classList.remove('ad-el');
        el.classList.remove('ad-inked');
      });
    };

    const prepareSection = (sec) => {
      const qa = (s, root = sec) => Array.from(root.querySelectorAll(s));
      let host = sec;
      let heading = null;
      let w1Els = [];
      let w2Els = [];
      let w3Els = [];
      let frames = [];
      let starTarget = null;
      let connectorTarget = null;
      let lassoTarget = null;
      let twoPass = false;

      if (sec.matches('main.doc > div > section, main.cmp-page .sources, main.cmp-page .cmp-cta')) {
        heading = sec.querySelector('h2, h3');
        const focal = sec.querySelector('table, .price-card.is-featured, blockquote');
        if (heading) w1Els.push(heading);
        if (focal) {
          frames.push(focal);
          starTarget = focal;
        }
        if (sec.matches('.cmp-cta')) {
          lassoTarget = sec.querySelector('.btn.dark');
          if (lassoTarget) w3Els.push(lassoTarget);
        }
        w2Els = Array.from(sec.children).filter(ch => ch !== heading && ch !== lassoTarget && !ch.contains(lassoTarget));
      } else {
        heading = sec.querySelector('h2.display');
        twoPass = Boolean(heading);

        if (sec.id === 'scenes') {
          const cards = qa('.scene');
          w1Els = qa('.sec-head');
          frames = cards;
          w2Els = cards;
          starTarget = cards[1] || cards[0] || null;
        } else if (sec.id === 'languages') {
          const mix = sec.querySelector('.mix');
          w1Els = qa('.langs-text');
          if (mix) {
            frames = [mix];
            w2Els = [mix];
            connectorTarget = mix;
            starTarget = mix;
          }
        } else if (sec.id === 'features') {
          host = sec.querySelector('.cap-sticky') || sec;
          const firstCard = sec.querySelector('.does-rail > .do');
          w1Els = qa('.cap-head-row');
          if (firstCard) {
            frames = [firstCard];
            starTarget = firstCard;
          }
          w2Els = qa('.cap-viewport');
        } else if (sec.id === 'paper-studio-section') {
          const wb = sec.querySelector('.studio-wb');
          w1Els = qa('.sec-head');
          if (wb) {
            frames = [wb];
            w2Els = [wb];
            starTarget = wb;
          }
        } else if (sec.id === 'away') {
          const cards = qa('.do');
          w1Els = qa('.sec-head');
          frames = cards.slice(0, 2);
          w2Els = cards;
          starTarget = cards[0] || null;
        } else if (sec.classList.contains('privacy')) {
          host = sec.querySelector('.wrap') || sec;
          const pipe = sec.querySelector('.pipe-card');
          const pfig = sec.querySelector('.priv-fig');
          const focal = pipe || pfig;
          w1Els = qa('.loc-head, .priv-head');
          if (focal) {
            frames = [focal];
            starTarget = focal;
          }
          w2Els = qa('.loc-grid, .pipe-card, .loc-foot, .priv-fig');
        } else if (sec.id === 'anatomy') {
          const st = sec.querySelector('.scrolly-stage');
          w1Els = qa('.scrolly-head');
          if (st) {
            frames = [st];
            starTarget = st;
          }
          w2Els = qa('.scrolly-beats, .scrolly-stage');
        } else if (sec.id === 'ecosystem') {
          const cards = qa('.eco-card');
          w1Els = qa('.eco-hub, .sec-head, .eco-tabs');
          frames = cards.slice(0, 3);
          w2Els = cards;
          starTarget = cards[1] || cards[0] || null;
        } else if (sec.id === 'compare') {
          const tbl = sec.querySelector('.tbl-scroll');
          w1Els = qa('.sec-head');
          if (tbl) {
            frames = [tbl];
            starTarget = tbl;
          }
          w2Els = qa('.tbl-scroll, .scroll-hint, .teaser-side');
        } else if (sec.id === 'ipad') {
          const pic = sec.querySelector('.ipad-pic');
          w1Els = qa('.ipad-text');
          if (pic) {
            frames = [pic];
            w2Els = [pic];
            starTarget = pic;
          }
        } else if (sec.id === 'download') {
          const cards = qa('.dl-card');
          const yours = sec.querySelector('.dl-card.is-yours') || cards[0] || null;
          lassoTarget = yours ? yours.querySelector('.btn') : null;
          w1Els = qa('.sec-head');
          frames = cards;
          w2Els = [...cards, ...qa('.first, .dl-req, .dl-ipad')];
          starTarget = yours;
          if (lassoTarget) w3Els = [lassoTarget];
        } else if (sec.id === 'faq') {
          const qaEl = sec.querySelector('.qa');
          w1Els = qa('.faq-grid > :first-child');
          if (qaEl) {
            frames = [qaEl];
            w2Els = [qaEl];
            connectorTarget = qaEl;
            starTarget = qaEl;
          }
        } else if (sec.classList.contains('final')) {
          const fr = sec.querySelector('.frame');
          const stack = sec.querySelector('.fr-stack');
          lassoTarget = sec.querySelector('.fr-text .btn.dark');
          w1Els = qa('.fr-text h2, .fr-text > p:not(.note)');
          frames = uniq([fr, stack]);
          w2Els = uniq([stack, sec.querySelector('.fr-art'), sec.querySelector('.fr-text .note')]);
          w3Els = qa('.fr-text .get');
          starTarget = stack || fr;
        } else {
          const focal = sec.querySelector('.tbl-scroll, .frame, .mix, .qa');
          if (heading) w1Els = [heading];
          if (focal) {
            frames = [focal];
            w2Els = [focal];
            starTarget = focal;
          }
        }
      }

      // Tag explicitly hidden elements inside this section (zero-orphan guarantee).
      w1Els = uniq(w1Els);
      w2Els = uniq(w2Els);
      w3Els = uniq(w3Els);
      const tagged = uniq([...w1Els, ...w2Els, ...w3Els]);
      if (!tagged.length) return null;

      sec.classList.add('ad-sec-wait');
      tagged.forEach(el => el.classList.add('ad-el'));
      return { host, heading, w1Els, w2Els, w3Els, frames, starTarget, connectorTarget, lassoTarget, twoPass };
    };

    const runSection = (sec) => {
      if (doneSet.has(sec)) return;
      const cfg = prepared.get(sec);
      if (!cfg) {
        finishSection(sec);
        return;
      }
      prepared.delete(sec);
      animateHost(cfg.host, {
        heading: cfg.heading,
        frames: cfg.frames,
        starTarget: cfg.starTarget,
        connectorTarget: cfg.connectorTarget,
        lassoTarget: cfg.lassoTarget,
        revealW1: cfg.w1Els,
        revealW2: cfg.w2Els,
        revealW3: cfg.w3Els,
        twoPass: cfg.twoPass,
        onDone: () => finishSection(sec),
      });
    };

    const io = new IntersectionObserver(entries => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const sec = entry.target;
        io.unobserve(sec);
        runSection(sec);
      }
    }, { threshold: 0.08, rootMargin: '0px 0px -4% 0px' });

    const sweepPassed = () => {
      for (const [sec] of Array.from(prepared)) {
        const r = sec.getBoundingClientRect();
        if (r.bottom < 0) {
          io.unobserve(sec);
          prepared.delete(sec);
          finishSection(sec);
        }
      }
    };

    targets.forEach(sec => {
      const r = sec.getBoundingClientRect();
      if (r.bottom < 0) return;
      const cfg = prepareSection(sec);
      if (cfg) {
        prepared.set(sec, cfg);
        io.observe(sec);
      }
    });

    addEventListener('scroll', sweepPassed, { passive: true });
    addEventListener('hashchange', () => {
      sweepPassed();
      if (location.hash) {
        const el = document.getElementById(location.hash.slice(1));
        if (el) {
          const sec = el.closest('section') || el;
          if (prepared.has(sec)) {
            io.unobserve(sec);
            runSection(sec);
          }
        }
      }
    }, { passive: true });

    reduced.addEventListener('change', e => {
      if (e.matches) {
        io.disconnect();
        document.querySelectorAll('.ad-sec-fx').forEach(el => el.remove());
        document.querySelectorAll('.ad-fx-host').forEach(el => el.classList.remove('ad-fx-host'));
        document.querySelectorAll('.ad-sec-wait').forEach(sec => finishSection(sec));
        html.classList.remove('ad-draft');
      }
    });
  })();

  // =========================================================================
  // 2. lab.shed.co.jp-inspired interactive acoustic privacy grid (.privacy .wrap)
  // =========================================================================
  (function initPrivacyGrid() {
    const wraps = Array.from(document.querySelectorAll('.privacy .wrap'));
    if (!wraps.length) return;

    wraps.forEach(wrap => {
      const canvas = document.createElement('canvas');
      canvas.className = 'loc-grid-fx';
      canvas.setAttribute('aria-hidden', 'true');
      wrap.prepend(canvas);
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      const pipe = wrap.querySelector('#pipe-card');
      const step = 34;
      const radius = 200;
      const maxPush = 16;
      let W = 0, H = 0, dpr = 1, cols = 0, rows = 0;
      let tx = 0, ty = 0, px = 0, py = 0, inside = false, amp = 0;
      let rippleR = 0, rippleA = 0, rcx = 0, rcy = 0;
      let raf = 0;

      const resize = () => {
        W = Math.max(1, wrap.clientWidth);
        H = Math.max(1, wrap.clientHeight);
        dpr = Math.min(devicePixelRatio || 1, 2);
        canvas.width = Math.round(W * dpr);
        canvas.height = Math.round(H * dpr);
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        cols = Math.ceil(W / step) + 2;
        rows = Math.ceil(H / step) + 2;
        if (!px && !py) { px = tx = W * 0.5; py = ty = H * 0.45; }
        draw();
      };

      const isByok = () => pipe?.dataset.mode === 'byok';
      const vertex = (c, r) => {
        const bx = (c - 0.5) * step;
        const by = (r - 0.5) * step;
        let dx = 0, dy = 0, e = 0;

        if (amp > 0.004) {
          const vx = bx - px, vy = by - py;
          const dist = Math.hypot(vx, vy);
          if (dist < radius && dist > 0.001) {
            const u = 1 - dist / radius;
            const s = u * u * (3 - 2 * u);
            const push = s * maxPush * amp;
            dx += (vx / dist) * push;
            dy += (vy / dist) * push;
            e = Math.max(e, s * amp);
          }
        }
        if (rippleA > 0.004) {
          const rx = bx - rcx, ry = by - rcy;
          const rdist = Math.hypot(rx, ry);
          const band = 72;
          const delta = Math.abs(rdist - rippleR);
          if (delta < band && rdist > 0.001) {
            const u = 1 - delta / band;
            const s = u * u;
            const push = s * 9 * rippleA;
            dx += (rx / rdist) * push;
            dy += (ry / rdist) * push;
            e = Math.max(e, s * rippleA * 0.85);
          }
        }
        return [bx + dx, by + dy, Math.min(1, e)];
      };

      const segColor = (e) => {
        if (e <= 0.02) return 'rgba(255,245,235,0.075)';
        const a = Math.min(0.86, 0.075 + e * 0.78);
        if (isByok()) {
          const g = Math.round(159 + e * 53);
          const b = Math.round(e * 121);
          return `rgba(245,${g},${b},${a.toFixed(3)})`;
        }
        const r = Math.round(220 + e * 35);
        const g = Math.round(68 + e * 72);
        const b = Math.round(32 + e * 70);
        return `rgba(${r},${g},${b},${a.toFixed(3)})`;
      };

      const draw = () => {
        ctx.clearRect(0, 0, W, H);
        const grid = new Array(rows);
        for (let r = 0; r < rows; r++) {
          const row = new Array(cols);
          for (let c = 0; c < cols; c++) row[c] = vertex(c, r);
          grid[r] = row;
        }
        // Horizontal segments
        for (let r = 0; r < rows; r++) {
          for (let c = 0; c < cols - 1; c++) {
            const a = grid[r][c], b = grid[r][c + 1];
            const e = (a[2] + b[2]) * 0.5;
            ctx.beginPath();
            ctx.moveTo(a[0], a[1]);
            ctx.lineTo(b[0], b[1]);
            ctx.strokeStyle = segColor(e);
            ctx.lineWidth = e > 0.02 ? 1 + e * 1.15 : 1;
            ctx.stroke();
          }
        }
        // Vertical segments
        for (let c = 0; c < cols; c++) {
          for (let r = 0; r < rows - 1; r++) {
            const a = grid[r][c], b = grid[r + 1][c];
            const e = (a[2] + b[2]) * 0.5;
            ctx.beginPath();
            ctx.moveTo(a[0], a[1]);
            ctx.lineTo(b[0], b[1]);
            ctx.strokeStyle = segColor(e);
            ctx.lineWidth = e > 0.02 ? 1 + e * 1.15 : 1;
            ctx.stroke();
          }
        }
      };

      const tick = () => {
        raf = 0;
        if (skipMotion()) { draw(); return; }
        px += (tx - px) * 0.16;
        py += (ty - py) * 0.16;
        amp += ((inside ? 1 : 0) - amp) * (inside ? 0.14 : 0.08);
        if (rippleA > 0.004) {
          rippleR += 15;
          rippleA *= 0.94;
          if (rippleA <= 0.004) rippleA = 0;
        }
        draw();
        if (inside || amp > 0.005 || Math.abs(tx - px) + Math.abs(ty - py) > 0.3 || rippleA > 0.005) {
          raf = requestAnimationFrame(tick);
        }
      };
      const wake = () => {
        if (!raf && !skipMotion()) raf = requestAnimationFrame(tick);
      };
      const triggerRipple = (x, y) => {
        if (skipMotion()) return;
        rcx = x ?? W * 0.5;
        rcy = y ?? H * 0.52;
        rippleR = 24;
        rippleA = 1;
        wake();
      };

      resize();
      if (skipMotion()) return;

      wrap.addEventListener('pointerenter', e => {
        const r = wrap.getBoundingClientRect();
        tx = e.clientX - r.left;
        ty = e.clientY - r.top;
        inside = true;
        wake();
      });
      wrap.addEventListener('pointermove', e => {
        const r = wrap.getBoundingClientRect();
        tx = e.clientX - r.left;
        ty = e.clientY - r.top;
        inside = true;
        wake();
      }, { passive: true });
      wrap.addEventListener('pointerleave', () => {
        inside = false;
        wake();
      });

      wrap.querySelectorAll('[data-pipe-btn]').forEach(btn => {
        btn.addEventListener('click', () => {
          const br = btn.getBoundingClientRect();
          const wr = wrap.getBoundingClientRect();
          setTimeout(() => triggerRipple(br.left - wr.left + br.width / 2, br.top - wr.top + br.height / 2), 16);
        });
      });

      if ('IntersectionObserver' in window) {
        const rio = new IntersectionObserver(entries => {
          if (entries.some(en => en.isIntersecting)) {
            rio.disconnect();
            triggerRipple(W * 0.5, H * 0.55);
          }
        }, { threshold: 0.2 });
        rio.observe(wrap);
      }

      if ('ResizeObserver' in window) {
        const ro = new ResizeObserver(resize);
        ro.observe(wrap);
      } else {
        addEventListener('resize', resize, { passive: true });
      }
      reduced.addEventListener('change', e => {
        if (e.matches) {
          if (raf) cancelAnimationFrame(raf);
          raf = 0; amp = 0; rippleA = 0; inside = false; draw();
        }
      });
    });
  })();

  // =========================================================================
  // 3. andmade.jp-inspired site-wide vertical editorial margin rail (.ed-rail)
  // =========================================================================
  (function initEditorialRail() {
    if (skipMotion()) return;
    const rail = document.createElement('aside');
    rail.className = 'ed-rail';
    rail.setAttribute('aria-hidden', 'true');
    const ch = document.createElement('span');
    ch.className = 'ed-ch';
    ch.textContent = 'Alcyo';
    const track = document.createElement('div');
    track.className = 'ed-track';
    const fill = document.createElement('i');
    fill.className = 'ed-fill';
    track.append(fill);
    const pct = document.createElement('span');
    pct.className = 'ed-pct';
    pct.textContent = '00%';
    rail.append(ch, track, pct);
    document.body.append(rail);

    const sections = Array.from(document.querySelectorAll('main > section, main.doc section'));
    let lastLabel = 'Alcyo';
    let queued = false;

    const sectionLabel = (sec) => {
      if (!sec) return 'Alcyo';
      if (sec.classList.contains('hero')) return 'Alcyo';
      const kicker = sec.querySelector('.ch-kicker, .kicker');
      if (kicker && kicker.textContent.trim()) return kicker.textContent.trim().slice(0, 26);
      const firstLine = sec.querySelector('h2.display .l > span, h1.display .l > span');
      if (firstLine && firstLine.textContent.trim()) {
        return firstLine.textContent.replace(/[,，:：.。]+$/, '').trim().slice(0, 24);
      }
      const h = sec.querySelector('h2, h1');
      if (h && h.textContent.trim()) return h.textContent.replace(/\s+/g, ' ').trim().slice(0, 24);
      return 'Alcyo';
    };

    const update = () => {
      queued = false;
      const maxScroll = Math.max(0, document.documentElement.scrollHeight - innerHeight);
      const show = maxScroll > 260 && scrollY > 140;
      rail.classList.toggle('is-on', show);
      const p = maxScroll > 0 ? Math.max(0, Math.min(1, scrollY / maxScroll)) : 0;
      fill.style.transform = `scaleY(${p.toFixed(4)})`;
      pct.textContent = String(Math.round(p * 100)).padStart(2, '0') + '%';
      const probe = innerHeight * 0.34;
      let active = null;
      for (const sec of sections) {
        const r = sec.getBoundingClientRect();
        if (r.top <= probe && r.bottom > probe) {
          active = sec;
          break;
        }
      }
      const label = sectionLabel(active);
      if (label !== lastLabel) {
        lastLabel = label;
        ch.textContent = label;
      }
    };

    const scheduleUpdate = () => {
      if (queued) return;
      queued = true;
      requestAnimationFrame(update);
    };

    addEventListener('scroll', scheduleUpdate, { passive: true });
    addEventListener('resize', scheduleUpdate, { passive: true });
    update();
  })();
})();
