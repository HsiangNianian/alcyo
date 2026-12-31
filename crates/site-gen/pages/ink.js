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
  // 1. Site-wide Alcyo clockwise pen-drawing reveal (100% component coverage)
  // =========================================================================
  (function initSiteInk() {
    const emitHeroDone = () => {
      if (window.__alcyoHeroDone) return;
      window.__alcyoHeroDone = true;
      dispatchEvent(new Event('alcyo:hero-done'));
    };
    if (skipMotion()) {
      html.classList.add('ad-done');
      html.classList.remove('ad-draft');
      emitHeroDone();
      return;
    }

    const addPath = (svg, cls, d, delayMs = 0) => {
      const p = mkSvg('path', { class: `ad-ink ${cls}`, pathLength: '100', d });
      if (delayMs) p.style.setProperty('--ad-d', delayMs + 'ms');
      svg.append(p);
      return p;
    };

    const isVisibleBox = (el) => {
      if (!el) return false;
      if (el.closest('details:not([open])')) return false;
      if (getComputedStyle(el).display === 'none') return false;
      const r = el.getBoundingClientRect();
      return r.width >= 20 && r.height >= 14;
    };

    const sortReadingOrder = (els) => els.slice().sort((a, b) => {
      const ra = a.getBoundingClientRect();
      const rb = b.getBoundingClientRect();
      const rowA = Math.round(ra.top / 48);
      const rowB = Math.round(rb.top / 48);
      return rowA !== rowB ? rowA - rowB : ra.left - rb.left;
    });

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

    const ruleD = (x1, y, x2, bow = -1.8) =>
      `M${r1(x1)} ${r1(y + 0.8)} Q${r1((x1 + x2) / 2)} ${r1(y + bow)} ${r1(x2)} ${r1(y - 0.5)}`;

    // Single continuous clockwise rounded rectangle starting near top-left with subtle overshoot.
    const cwBoxD = (x, y, w, h, rad = 16) => {
      const r = Math.min(rad, w / 2, h / 2);
      const ov = Math.min(10, Math.max(4, w * 0.035));
      return `M${r1(x + r)} ${r1(y + 0.8)} `
        + `Q${r1(x + w * 0.5)} ${r1(y - 2)} ${r1(x + w - r)} ${r1(y + 0.5)} `
        + `Q${r1(x + w + 0.5)} ${r1(y + 0.4)} ${r1(x + w + 0.4)} ${r1(y + r)} `
        + `Q${r1(x + w + 2)} ${r1(y + h * 0.5)} ${r1(x + w - 0.5)} ${r1(y + h - r)} `
        + `Q${r1(x + w - 0.4)} ${r1(y + h + 0.6)} ${r1(x + w - r)} ${r1(y + h + 0.2)} `
        + `Q${r1(x + w * 0.5)} ${r1(y + h + 2.1)} ${r1(x + r)} ${r1(y + h - 0.4)} `
        + `Q${r1(x - 0.6)} ${r1(y + h - 0.2)} ${r1(x - 0.4)} ${r1(y + h - r)} `
        + `Q${r1(x - 2)} ${r1(y + h * 0.48)} ${r1(x + 0.4)} ${r1(y + r)} `
        + `Q${r1(x + 0.2)} ${r1(y - 0.4)} ${r1(x + r)} ${r1(y - 0.6)} `
        + `L${r1(x + r + ov)} ${r1(y - 0.8)}`;
    };

    const drawHighlighter = (svg, heading, hostRect) => {
      if (!heading || !isVisibleBox(heading)) return null;
      const em = heading.querySelector('em');
      const target = em || heading;
      let rects = textRects(target);
      if (!em && rects.length) {
        const maxBottom = Math.max(...rects.map(r => r.bottom));
        rects = rects.filter(r => Math.abs(r.bottom - maxBottom) < 16);
      }
      let d = '';
      if (rects.length) {
        const x1 = Math.max(-4, Math.min(...rects.map(r => r.left)) - hostRect.left - 4);
        const x2 = Math.min(hostRect.width + 6, Math.max(...rects.map(r => r.right)) - hostRect.left + 6);
        const yBox = (target.classList && target.classList.contains('l'))
          ? target.getBoundingClientRect()
          : (target.closest('.l') ? target.closest('.l').getBoundingClientRect() : null);
        const top = yBox ? yBox.top : Math.min(...rects.map(r => r.top));
        const bottom = yBox ? yBox.bottom : Math.max(...rects.map(r => r.bottom));
        const y = top - hostRect.top + (bottom - top) * 0.62;
        if (x2 - x1 >= 14) d = ruleD(x1, y, x2, -2.1);
      }
      if (!d) {
        const hr = rectRel(heading, hostRect);
        if (!hr) return null;
        d = ruleD(Math.max(0, hr.x - 3), hr.y + hr.h * 0.72, Math.min(hostRect.width, hr.x + Math.min(hr.w * 0.78, 320)), -2);
      }
      return d ? addPath(svg, 'ad-ink--hl', d) : null;
    };

    // Two-pass underlines emit TWO separate L->R strokes so pass 2 visibly follows pass 1.
    const drawUnderline = (svg, heading, hostRect, twoPass) => {
      if (!heading || !isVisibleBox(heading)) return [];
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
        if (!hr) return [];
        x1 = Math.max(0, hr.x - 2);
        x2 = Math.min(hostRect.width, hr.x + Math.min(hr.w, 460));
        y = hr.y + hr.h + 3;
      }
      if (x2 - x1 < 24) return [];
      x2 = Math.min(x2, x1 + 520);
      const out = [addPath(svg, 'ad-ink--red', ruleD(x1, y, x2, -3.6))];
      if (twoPass) out.push(addPath(svg, 'ad-ink--red', ruleD(x1 + 10, y + 5.6, x2 - 14, -2.4), 150));
      return out;
    };

    const drawClockwiseBox = (svg, el, hostRect, cls = 'ad-ink--charcoal', rad = 16) => {
      if (!isVisibleBox(el)) return null;
      const b = rectRel(el, hostRect);
      if (!b || b.w < 24 || b.h < 20) return null;
      return addPath(svg, cls, cwBoxD(b.x - 5, b.y - 5, b.w + 10, b.h + 10, rad));
    };

    const drawClockwisePill = (svg, el, hostRect, cls = 'ad-ink--pill') => {
      if (!isVisibleBox(el)) return null;
      const b = rectRel(el, hostRect);
      if (!b || b.w < 24 || b.h < 18) return null;
      return addPath(svg, cls, cwBoxD(b.x - 4, b.y - 4, b.w + 8, b.h + 8, (b.h + 8) / 2));
    };

    const drawSubtleRule = (svg, el, hostRect) => {
      if (!isVisibleBox(el)) return null;
      const b = rectRel(el, hostRect);
      if (!b || b.w < 24) return null;
      return addPath(svg, 'ad-ink--pill', ruleD(b.x, b.y + b.h + 2, b.x + Math.min(b.w, 420), -1.3));
    };

    const drawStar = (svg, el, hostRect) => {
      if (!isVisibleBox(el)) return null;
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
      if (innerWidth < 900 || !heading || !targetEl || !isVisibleBox(targetEl)) return [];
      const tb = rectRel(targetEl, hostRect);
      if (!tb) return [];
      const em = heading.querySelector('em');
      let anchorRight = 0, anchorY = 0;
      const er = em ? textRects(em) : [];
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
        `M${r1(ex - al * Math.cos(ang - 0.52))} ${r1(ey - al * Math.sin(ang - 0.52))} L${r1(ex)} ${r1(ey)} L${r1(ex - al * Math.cos(ang + 0.52))} ${r1(ey - al * Math.sin(ang + 0.52))}`, 240);
      return [line, head];
    };

    const drawLasso = (svg, btn, hostRect) => {
      if (!isVisibleBox(btn)) return null;
      const b = rectRel(btn, hostRect);
      if (!b || b.w < 40 || b.h < 20) return null;
      const lx = b.x - 10, ly = b.y - 6, lw = b.w + 20, lh = b.h + 12;
      const lcx = lx + lw / 2, lcy = ly + lh / 2;
      const d = `M${r1(lx + 10)} ${r1(ly + 1.5)} `
        + `C${r1(lcx)} ${r1(ly - 4.5)}, ${r1(lx + lw + 4)} ${r1(ly - 2)}, ${r1(lx + lw + 3)} ${r1(lcy - 1)} `
        + `C${r1(lx + lw + 5)} ${r1(ly + lh + 4)}, ${r1(lx + 14)} ${r1(ly + lh + 5)}, ${r1(lx + 3)} ${r1(lcy + 2)} `
        + `C${r1(lx - 4)} ${r1(ly + 2)}, ${r1(lx + 4)} ${r1(ly - 2)}, ${r1(lx + 26)} ${r1(ly - 1)}`;
      return addPath(svg, 'ad-ink--loop', d);
    };

    const uniq = (arr) => Array.from(new Set(arr.filter(Boolean)));
    const revealEls = (els) => {
      for (const el of els) {
        if (el) el.classList.add('ad-inked');
      }
    };

    // Strict ordered clockwise sequencer: each step traces its ink BEFORE elements materialize.
    const animateSteps = (host, rawSteps, opts = {}) => {
      const steps = (rawSteps || []).filter(s => s && ((s.els && s.els.length) || typeof s.draw === 'function'));
      const scope = opts.scope || host;
      let materialized = false;
      const markMaterialized = () => {
        if (materialized) return;
        materialized = true;
        if (typeof opts.onMaterialized === 'function') opts.onMaterialized();
      };
      const finish = () => {
        markMaterialized();
        if (typeof opts.onDone === 'function') opts.onDone();
      };
      const revealScopeAll = () => {
        if (scope?.classList?.contains('ad-el')) scope.classList.add('ad-inked');
        scope?.querySelectorAll('.ad-el').forEach(el => el.classList.add('ad-inked'));
      };
      const revealAllNow = () => {
        steps.forEach(s => revealEls(s.els || []));
        revealScopeAll();
        finish();
      };

      if (!host || skipMotion() || !steps.length) {
        revealAllNow();
        return { abort() {} };
      }
      const hostRect = host.getBoundingClientRect();
      if (hostRect.width < 60 || hostRect.height < 36) {
        revealAllNow();
        return { abort() {} };
      }

      const addedHostPos = getComputedStyle(host).position === 'static';
      if (addedHostPos) host.classList.add('ad-fx-host');
      const isDark = Boolean(host.closest('.privacy') || host.classList.contains('privacy'));

      const svg = mkSvg('svg', {
        class: 'ad-sec-fx' + (isDark ? ' is-dark' : ''),
        viewBox: `0 0 ${Math.round(hostRect.width)} ${Math.round(hostRect.height)}`,
        'aria-hidden': 'true',
      });

      const prepared = steps.map(s => {
        const paths = s.draw ? [].concat(s.draw(svg, hostRect)).filter(Boolean) : [];
        const star = s.star ? drawStar(svg, s.star, hostRect) : null;
        return { els: uniq(s.els || []), paths, star, gap: s.gap ?? 110, lead: s.lead ?? 280 };
      });

      const hasAnyStroke = prepared.some(s => s.paths.length || s.star);
      if (!hasAnyStroke) {
        if (addedHostPos) host.classList.remove('ad-fx-host');
        revealAllNow();
        return { abort() {} };
      }

      host.append(svg);
      // Force initial layout flush so stroke-dashoffset: 106 -> 0 animates smoothly clockwise.
      void svg.getBoundingClientRect();

      let cleaned = false;
      const timers = [];
      const after = (fn, ms) => {
        const id = setTimeout(fn, ms);
        timers.push(id);
        return id;
      };
      const cleanup = () => {
        if (cleaned) return;
        cleaned = true;
        timers.forEach(clearTimeout);
        timers.length = 0;
        svg.remove();
        if (addedHostPos && !host.querySelector('.ad-sec-fx')) host.classList.remove('ad-fx-host');
        revealAllNow();
      };
      const totalEst = prepared.reduce((acc, s) => acc + (s.paths.length ? s.lead + s.gap : 90), 0);
      const failsafe = after(cleanup, Math.max(2800, totalEst + 1800));

      let cursor = 20;
      let maxFadeAt = 0;
      prepared.forEach((step, idx) => {
        const startAt = cursor;
        const hasStroke = step.paths.length > 0;
        if (hasStroke) {
          after(() => step.paths.forEach(p => p.classList.add('is-drawn')), startAt);
        }
        const showAt = hasStroke ? startAt + step.lead : startAt;
        after(() => {
          revealEls(step.els);
          if (step.star) step.star.classList.add('is-drawn');
          if (idx === prepared.length - 1) {
            revealScopeAll();
            markMaterialized();
          }
        }, showAt);
        if (hasStroke || step.star) {
          const fadeAt = showAt + (step.star ? 440 : 340);
          maxFadeAt = Math.max(maxFadeAt, fadeAt);
          after(() => {
            step.paths.forEach(p => p.classList.add('is-gone'));
            if (step.star) step.star.classList.add('is-gone');
          }, fadeAt);
        }
        cursor = showAt + (idx === prepared.length - 1 ? 0 : step.gap);
      });

      after(() => {
        svg.classList.add('is-out');
        svg.addEventListener('transitionend', e => {
          if (e.target === svg) {
            clearTimeout(failsafe);
            cleanup();
          }
        });
        after(() => { clearTimeout(failsafe); cleanup(); }, 480);
      }, Math.max(cursor + 460, maxFadeAt + 420));

      return { abort: cleanup };
    };

    const isHome = document.body.classList.contains('page-home');
    const targetSelector = isHome
      ? 'main > section:not(.hero)'
      : 'main > section:not(:first-child):not(.cmp-highlights), main.doc > div > section:not(:first-child), main.pricing-page > section, main.cmp-page .cmp-notes, main.cmp-page .sources, main.cmp-page .cmp-cta';
    const targets = Array.from(document.querySelectorAll(targetSelector));
    const resolveHashSection = (rawHash) => {
      if (!rawHash || rawHash.length < 2) return null;
      let id = rawHash.slice(1);
      try { id = decodeURIComponent(id); } catch {}
      const el = document.getElementById(id);
      if (!el) return null;
      return targets.find(t => t === el || t.contains(el)) || null;
    };

    // A) Subpage opening entrance (strict top-to-bottom, left-to-right clockwise).
    if (!isHome) {
      let draftCleaned = false;
      let subpageAnim = null;
      const clearSubpageDraft = () => {
        if (draftCleaned) return;
        draftCleaned = true;
        removeEventListener('hashchange', onSubpageJump);
        removeEventListener('alcyo:hash-jump', onSubpageJump);
        html.classList.add('ad-done');
        html.classList.remove('ad-draft');
        document.querySelectorAll('main .ad-inked').forEach(el => el.classList.remove('ad-inked'));
        emitHeroDone();
      };
      const outerFailsafe = setTimeout(clearSubpageDraft, 3200);
      const onSubpageJump = (e) => {
        if (draftCleaned) return;
        const hash = (e && e.detail && e.detail.hash) || location.hash;
        if (!resolveHashSection(hash)) return;
        clearTimeout(outerFailsafe);
        if (subpageAnim) subpageAnim.abort();
        clearSubpageDraft();
      };
      addEventListener('hashchange', onSubpageJump);
      addEventListener('alcyo:hash-jump', onSubpageJump);

      const runSubpageHero = () => {
        if (draftCleaned) return;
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
        if (resolveHashSection(location.hash) || heading.getBoundingClientRect().bottom < 40) {
          clearTimeout(outerFailsafe);
          clearSubpageDraft();
          return;
        }
        const inTop = el => isVisibleBox(el) && el.getBoundingClientRect().top < innerHeight * 1.2;
        const steps = [];

        steps.push({
          els: uniq([
            heading,
            ...Array.from(main.querySelectorAll('.price-lead, .price-promises, .res-lead, .cmp-lede, .cmp-meta, .how-lede, .demo-lede, .nf-badges, .nf-lede, .nf-links')),
          ]),
          draw: (svg, hr) => [drawHighlighter(svg, heading, hr), ...drawUnderline(svg, heading, hr, true)].filter(Boolean),
          lead: 260,
          gap: 120,
        });

        const priceCards = sortReadingOrder(Array.from(main.querySelectorAll('.price-grid .price-card')).filter(inTop));
        if (priceCards.length) {
          priceCards.forEach(card => {
            const featured = card.classList.contains('is-featured');
            steps.push({
              els: [card],
              draw: (svg, hr) => [drawClockwiseBox(svg, card, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: featured ? card : null,
              lead: 320,
              gap: 95,
            });
            const btn = card.querySelector('.btn');
            if (btn && inTop(btn)) {
              steps.push({
                els: [btn],
                draw: (svg, hr) => [featured ? drawLasso(svg, btn, hr) : drawClockwisePill(svg, btn, hr)].filter(Boolean),
                lead: 260,
                gap: 95,
              });
            }
          });
          const note = main.querySelector('.price-note');
          if (note && inTop(note)) {
            steps.push({
              els: [note],
              draw: (svg, hr) => [drawClockwisePill(svg, note, hr)].filter(Boolean),
              lead: 200,
              gap: 80,
            });
          }
        } else if (main.classList.contains('doc')) {
          const pillars = sortReadingOrder(Array.from(main.querySelectorAll('.res-pillars .res-pillar')).filter(inTop));
          if (pillars.length) {
            pillars.forEach(p => {
              steps.push({
                els: [p],
                draw: (svg, hr) => [drawClockwiseBox(svg, p, hr, 'ad-ink--charcoal', 16)].filter(Boolean),
                lead: 220,
                gap: 70,
              });
            });
          }
          const aside = main.querySelector('main.doc > aside');
          if (inTop(aside)) {
            steps.push({
              els: [aside],
              draw: (svg, hr) => [drawClockwiseBox(svg, aside, hr, 'ad-ink--charcoal', 16)].filter(Boolean),
              lead: 300,
              gap: 110,
            });
          }
          const firstSec = main.querySelector('main.doc > div > section:first-child');
          if (inTop(firstSec)) {
            const h2 = firstSec.querySelector('h2, h3');
            const tbl = Array.from(firstSec.querySelectorAll('table, blockquote')).find(inTop) || null;
            steps.push({
              els: [firstSec],
              draw: (svg, hr) => [
                drawClockwiseBox(svg, firstSec, hr, 'ad-ink--charcoal', 18),
                h2 ? drawHighlighter(svg, h2, hr) : null,
                ...(h2 ? drawUnderline(svg, h2, hr, false) : []),
                tbl ? drawClockwiseBox(svg, tbl, hr, 'ad-ink--pill', 10) : null,
              ].filter(Boolean),
              star: tbl,
              lead: 320,
              gap: 110,
            });
          }
        } else {
          const cmpHis = sortReadingOrder(Array.from(main.querySelectorAll('.cmp-highlights .cmp-hi')).filter(inTop));
          cmpHis.forEach(card => {
            steps.push({
              els: [card],
              draw: (svg, hr) => [drawClockwiseBox(svg, card, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              lead: 240,
              gap: 75,
            });
          });
          const focals = sortReadingOrder(
            ['.tbl-scroll', '.relay', '.how-fig:first-of-type', '.nf-board', '.demo-stage']
              .map(sel => main.querySelector(sel))
              .filter(inTop)
          );
          focals.forEach((el, i) => {
            steps.push({
              els: [el],
              draw: (svg, hr) => [drawClockwiseBox(svg, el, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: i === 0 ? el : null,
              lead: 320,
              gap: 95,
            });
          });
          const btns = Array.from(main.querySelectorAll('.nf-actions .btn, .cmp-cta .btn, .btn.dark')).filter(inTop);
          btns.slice(0, 2).forEach((btn, i) => {
            steps.push({
              els: uniq([btn, i === 0 ? main.querySelector('.nf-actions') : null]),
              draw: (svg, hr) => [btn.classList.contains('dark') ? drawLasso(svg, btn, hr) : drawClockwisePill(svg, btn, hr)].filter(Boolean),
              lead: 260,
              gap: 90,
            });
          });
        }

        subpageAnim = animateSteps(main, steps, {
          onMaterialized: () => {
            clearTimeout(outerFailsafe);
            clearSubpageDraft();
          },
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

    // B) Scroll-triggered draw-first reveal with direct #hash jump support.
    if (!targets.length || !('IntersectionObserver' in window)) return;

    const prepared = new Map();
    const doneSet = new Set();
    const queue = [];
    let running = false;
    let loaderReady = Boolean(window.__alcyoLoaderDone);
    let heroReady = Boolean(window.__alcyoHeroDone);
    let activeSec = null;
    let activeAnim = null;
    let jumpingToSec = null;
    let jumpTimer = 0;

    const isInViewport = (el) => {
      const r = el.getBoundingClientRect();
      return r.bottom > 24 && r.top < innerHeight * 0.98;
    };

    const finishSection = (sec) => {
      if (doneSet.has(sec)) return;
      doneSet.add(sec);
      sec.classList.remove('ad-sec-wait', 'ad-el', 'ad-inked');
      sec.classList.add('ad-sec-done');
      sec.querySelectorAll('.ad-el').forEach(el => {
        el.classList.remove('ad-el');
        el.classList.remove('ad-inked');
      });
    };

    const prepareSection = (sec) => {
      const qa = (s, root = sec) => Array.from(root.querySelectorAll(s));
      let host = sec;
      const steps = [];

      if (sec.matches('main.doc > div > section, main.pricing-page > section, main.cmp-page .cmp-notes, main.cmp-page .sources, main.cmp-page .cmp-cta')) {
        host = sec.parentElement || sec;
        const heading = sec.querySelector('h2, h3');
        steps.push({
          els: uniq([sec, heading]),
          draw: (svg, hr) => [
            drawClockwiseBox(svg, sec, hr, 'ad-ink--charcoal', 18),
            heading ? drawHighlighter(svg, heading, hr) : null,
            ...(heading ? drawUnderline(svg, heading, hr, false) : []),
          ].filter(Boolean),
          lead: 260,
          gap: 110,
        });
        const ctaGroup = sec.matches('.cmp-cta') ? sec.querySelector('.get') : null;
        const ctaBtns = ctaGroup ? Array.from(ctaGroup.querySelectorAll('a')) : [];
        const bodyEls = Array.from(sec.children).filter(ch => ch !== heading && ch !== ctaGroup);
        const visibleFocal = Array.from(sec.querySelectorAll('table, .price-card.is-featured, blockquote')).find(isVisibleBox) || null;
        if (bodyEls.length) {
          steps.push({
            els: bodyEls,
            draw: (svg, hr) => [
              visibleFocal ? drawClockwiseBox(svg, visibleFocal, hr, 'ad-ink--pill', 10) : drawSubtleRule(svg, bodyEls[0], hr),
            ].filter(Boolean),
            star: visibleFocal,
            lead: visibleFocal ? 300 : 180,
            gap: 100,
          });
        }
        ctaBtns.forEach((btn) => {
          if (!isVisibleBox(btn)) return;
          steps.push({
            els: [btn],
            draw: (svg, hr) => [btn.classList.contains('dark') ? drawLasso(svg, btn, hr) : drawClockwisePill(svg, btn, hr)].filter(Boolean),
            lead: 260,
            gap: 95,
          });
        });
      } else {
        const heading = sec.querySelector('h2.display');
        const headDraw = heading
          ? (svg, hr) => [drawHighlighter(svg, heading, hr), ...drawUnderline(svg, heading, hr, true)].filter(Boolean)
          : null;

        if (sec.id === 'scenes') {
          steps.push({ els: qa('.sec-head'), draw: headDraw, lead: 260, gap: 120 });
          sortReadingOrder(qa('.scene')).forEach((card, i) => {
            steps.push({
              els: [card],
              draw: (svg, hr) => [drawClockwiseBox(svg, card, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: i === 1 ? card : null,
              lead: 320,
              gap: 95,
            });
          });
        } else if (sec.id === 'languages') {
          const mix = sec.querySelector('.mix');
          steps.push({ els: qa('.langs-text'), draw: headDraw, lead: 260, gap: 120 });
          if (mix) {
            steps.push({
              els: [mix],
              draw: (svg, hr) => [...drawConnector(svg, heading, mix, hr), drawClockwiseBox(svg, mix, hr, 'ad-ink--charcoal', 20)].filter(Boolean),
              star: mix,
              lead: 320,
              gap: 100,
            });
          }
        } else if (sec.id === 'features') {
          host = sec.querySelector('.cap-sticky') || sec;
          const headRow = sec.querySelector('.cap-head-row');
          steps.push({ els: headRow ? [headRow] : [], draw: headDraw, lead: 260, gap: 120 });
          const hostR = host.getBoundingClientRect();
          const visCards = qa('.does-rail > .do, .cap-doc').filter(c => {
            const r = c.getBoundingClientRect();
            return r.width > 40 && r.left < hostR.right + 40 && r.right > hostR.left - 10;
          });
          steps.push({
            els: qa('.cap-viewport'),
            draw: (svg, hr) => visCards.slice(0, 3).map(c => drawClockwiseBox(svg, c, hr, 'ad-ink--charcoal', 20)).filter(Boolean),
            star: visCards[0] || null,
            lead: 320,
            gap: 100,
          });
        } else if (sec.id === 'paper-studio-section') {
          const wb = sec.querySelector('.studio-wb');
          steps.push({ els: qa('.sec-head'), draw: headDraw, lead: 260, gap: 120 });
          if (wb) {
            steps.push({
              els: [wb],
              draw: (svg, hr) => [drawClockwiseBox(svg, wb, hr, 'ad-ink--charcoal', 22)].filter(Boolean),
              star: wb,
              lead: 320,
              gap: 100,
            });
          }
        } else if (sec.id === 'away') {
          steps.push({ els: qa('.sec-head'), draw: headDraw, lead: 260, gap: 120 });
          sortReadingOrder(qa('.do')).forEach((card, i) => {
            steps.push({
              els: [card],
              draw: (svg, hr) => [drawClockwiseBox(svg, card, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: i === 0 ? card : null,
              lead: 260,
              gap: 85,
            });
          });
        } else if (sec.classList.contains('privacy')) {
          host = sec;
          const wrap = sec.querySelector('.wrap');
          const pipe = sec.querySelector('.pipe-card');
          const pfig = sec.querySelector('.priv-fig');
          const focal = pipe || pfig;
          if (wrap) {
            steps.push({
              els: [wrap],
              draw: (svg, hr) => [drawClockwiseBox(svg, wrap, hr, 'ad-ink--shell', 28)].filter(Boolean),
              lead: 280,
              gap: 95,
            });
          }
          steps.push({ els: qa('.loc-head, .priv-head'), draw: headDraw, lead: 260, gap: 110 });
          sortReadingOrder(qa('.loc-grid > div')).forEach(item => {
            steps.push({
              els: [item],
              draw: (svg, hr) => [drawClockwiseBox(svg, item, hr, 'ad-ink--pill', 12)].filter(Boolean),
              lead: 200,
              gap: 75,
            });
          });
          if (focal) {
            steps.push({
              els: [focal],
              draw: (svg, hr) => [drawClockwiseBox(svg, focal, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: focal,
              lead: 320,
              gap: 100,
            });
          }
          const foot = sec.querySelector('.loc-foot');
          if (foot) {
            steps.push({
              els: [foot],
              draw: (svg, hr) => [drawSubtleRule(svg, foot, hr)].filter(Boolean),
              lead: 160,
              gap: 80,
            });
          }
        } else if (sec.id === 'anatomy') {
          const beats = sec.querySelector('.scrolly-beats');
          const st = sec.querySelector('.scrolly-stage');
          steps.push({ els: qa('.scrolly-head'), draw: headDraw, lead: 260, gap: 120 });
          if (beats) {
            steps.push({
              els: [beats],
              draw: (svg, hr) => [drawClockwiseBox(svg, beats, hr, 'ad-ink--pill', 14)].filter(Boolean),
              lead: 250,
              gap: 90,
            });
          }
          if (st) {
            steps.push({
              els: [st],
              draw: (svg, hr) => [drawClockwiseBox(svg, st, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: st,
              lead: 320,
              gap: 100,
            });
          }
        } else if (sec.id === 'ecosystem') {
          const hub = sec.querySelector('.eco-hub');
          if (hub) {
            steps.push({
              els: [hub],
              draw: (svg, hr) => [drawClockwisePill(svg, hub, hr)].filter(Boolean),
              lead: 220,
              gap: 90,
            });
          }
          steps.push({ els: qa('.sec-head'), draw: headDraw, lead: 250, gap: 110 });
          const tabs = sec.querySelector('.eco-tabs');
          if (tabs) {
            steps.push({
              els: [tabs],
              draw: (svg, hr) => [drawClockwisePill(svg, tabs, hr)].filter(Boolean),
              lead: 200,
              gap: 85,
            });
          }
          sortReadingOrder(qa('.eco-card')).forEach((card, i) => {
            steps.push({
              els: [card],
              draw: (svg, hr) => [drawClockwiseBox(svg, card, hr, 'ad-ink--charcoal', 16)].filter(Boolean),
              star: i === 1 ? card : null,
              lead: 200,
              gap: 65,
            });
          });
        } else if (sec.id === 'compare') {
          const tbl = sec.querySelector('.tbl-scroll');
          const side = sec.querySelector('.teaser-side');
          steps.push({ els: qa('.sec-head'), draw: headDraw, lead: 260, gap: 120 });
          if (tbl) {
            steps.push({
              els: [tbl],
              draw: (svg, hr) => [drawClockwiseBox(svg, tbl, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: tbl,
              lead: 320,
              gap: 100,
            });
          }
          if (side) {
            steps.push({
              els: uniq([side, sec.querySelector('.scroll-hint')]),
              draw: (svg, hr) => [drawSubtleRule(svg, side, hr)].filter(Boolean),
              lead: 160,
              gap: 80,
            });
          }
        } else if (sec.id === 'ipad') {
          const card = sec.querySelector('.ipad-card');
          if (card) {
            steps.push({
              els: [card],
              draw: (svg, hr) => [drawClockwiseBox(svg, card, hr, 'ad-ink--charcoal', 24)].filter(Boolean),
              lead: 260,
              gap: 90,
            });
          }
          const pic = sec.querySelector('.ipad-pic');
          if (pic) {
            steps.push({
              els: [pic],
              draw: (svg, hr) => [drawClockwiseBox(svg, pic, hr, 'ad-ink--charcoal', 24)].filter(Boolean),
              star: pic,
              lead: 320,
              gap: 110,
            });
          }
          steps.push({ els: qa('.ipad-text'), draw: headDraw, lead: 260, gap: 100 });
        } else if (sec.id === 'download') {
          steps.push({ els: qa('.sec-head'), draw: headDraw, lead: 260, gap: 120 });
          const cards = sortReadingOrder(qa('.dl-card'));
          const yours = sec.querySelector('.dl-card.is-yours') || cards[0] || null;
          cards.forEach(card => {
            steps.push({
              els: [card],
              draw: (svg, hr) => [drawClockwiseBox(svg, card, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: card === yours ? card : null,
              lead: 280,
              gap: 85,
            });
          });
          const btn = yours ? yours.querySelector('.btn') : null;
          if (btn) {
            steps.push({
              els: [btn],
              draw: (svg, hr) => [drawLasso(svg, btn, hr)].filter(Boolean),
              lead: 260,
              gap: 90,
            });
          }
          const first = sec.querySelector('.first');
          if (first) {
            steps.push({
              els: [first],
              draw: (svg, hr) => [drawClockwiseBox(svg, first, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              lead: 260,
              gap: 85,
            });
          }
          const foot = qa('.dl-req, .dl-ipad');
          if (foot.length) {
            steps.push({
              els: foot,
              draw: (svg, hr) => [drawSubtleRule(svg, foot[0], hr)].filter(Boolean),
              lead: 150,
              gap: 75,
            });
          }
        } else if (sec.id === 'faq') {
          const qaEl = sec.querySelector('.qa');
          steps.push({ els: qa('.faq-grid > :first-child'), draw: headDraw, lead: 260, gap: 120 });
          if (qaEl) {
            steps.push({
              els: [qaEl],
              draw: (svg, hr) => [...drawConnector(svg, heading, qaEl, hr), drawClockwiseBox(svg, qaEl, hr, 'ad-ink--charcoal', 16)].filter(Boolean),
              star: qaEl,
              lead: 320,
              gap: 100,
            });
          }
        } else if (sec.classList.contains('final')) {
          const fr = sec.querySelector('.frame');
          const stack = sec.querySelector('.fr-stack');
          const btns = qa('.fr-text .get > a');
          const note = sec.querySelector('.fr-text .note');
          if (fr) {
            steps.push({
              els: [fr],
              draw: (svg, hr) => [drawClockwiseBox(svg, fr, hr, 'ad-ink--charcoal', 24)].filter(Boolean),
              lead: 260,
              gap: 90,
            });
          }
          steps.push({ els: qa('.fr-text h2, .fr-text > p:not(.note)'), draw: headDraw, lead: 260, gap: 120 });
          btns.forEach((btn, i) => {
            steps.push({
              els: [btn],
              draw: (svg, hr) => [i === 0 ? drawLasso(svg, btn, hr) : drawClockwisePill(svg, btn, hr)].filter(Boolean),
              lead: 250,
              gap: 85,
            });
          });
          if (note) {
            steps.push({
              els: [note],
              draw: (svg, hr) => [drawSubtleRule(svg, note, hr)].filter(Boolean),
              lead: 160,
              gap: 85,
            });
          }
          if (stack) {
            steps.push({
              els: uniq([stack, sec.querySelector('.fr-art')]),
              draw: (svg, hr) => [drawClockwiseBox(svg, stack, hr, 'ad-ink--charcoal', 14)].filter(Boolean),
              star: stack,
              lead: 320,
              gap: 100,
            });
          }
        } else {
          const focal = sec.querySelector('.tbl-scroll, .frame, .mix, .qa');
          if (heading) steps.push({ els: [heading], draw: headDraw, lead: 260, gap: 110 });
          if (focal) {
            steps.push({
              els: [focal],
              draw: (svg, hr) => [drawClockwiseBox(svg, focal, hr, 'ad-ink--charcoal', 18)].filter(Boolean),
              star: focal,
              lead: 300,
              gap: 100,
            });
          }
        }
      }

      const tagged = uniq(steps.flatMap(s => s.els || []));
      if (!tagged.length) return null;

      sec.classList.add('ad-sec-wait');
      tagged.forEach(el => el.classList.add('ad-el'));
      return { host, steps };
    };

    const pumpQueue = () => {
      if (!loaderReady || !heroReady || running || !queue.length) return;
      for (let i = queue.length - 1; i >= 0; i--) {
        const s = queue[i];
        if (doneSet.has(s) || s.getBoundingClientRect().bottom < 0) {
          queue.splice(i, 1);
          prepared.delete(s);
          finishSection(s);
        }
      }
      if (!queue.length) return;
      queue.sort((a, b) => {
        const va = isInViewport(a) ? 0 : 1;
        const vb = isInViewport(b) ? 0 : 1;
        if (va !== vb) return va - vb;
        return a.getBoundingClientRect().top - b.getBoundingClientRect().top;
      });
      const sec = queue.shift();
      if (doneSet.has(sec)) { pumpQueue(); return; }
      const cfg = prepared.get(sec);
      if (!cfg) {
        finishSection(sec);
        pumpQueue();
        return;
      }
      prepared.delete(sec);
      running = true;
      activeSec = sec;
      activeAnim = animateSteps(cfg.host, cfg.steps, {
        scope: sec,
        onMaterialized: () => {
          if (activeSec === sec) {
            running = false;
            pumpQueue();
          }
        },
        onDone: () => {
          finishSection(sec);
          if (activeSec === sec) {
            activeSec = null;
            activeAnim = null;
            if (running) { running = false; pumpQueue(); }
          }
        },
      });
    };

    const enqueue = (sec, front = false) => {
      if (doneSet.has(sec) || !prepared.has(sec)) return;
      if (jumpingToSec && sec !== jumpingToSec) return;
      if (jumpingToSec && sec === jumpingToSec) {
        jumpingToSec = null;
        clearTimeout(jumpTimer);
        front = true;
      }
      const existing = queue.indexOf(sec);
      if (existing >= 0) {
        if (front && existing > 0) {
          queue.splice(existing, 1);
          queue.unshift(sec);
        }
        pumpQueue();
        return;
      }
      if (front) queue.unshift(sec);
      else queue.push(sec);
      pumpQueue();
    };

    const io = new IntersectionObserver(entries => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const sec = entry.target;
        if (jumpingToSec && sec !== jumpingToSec) continue;
        io.unobserve(sec);
        enqueue(sec);
      }
    }, { threshold: 0.08, rootMargin: '0px 0px -4% 0px' });

    const skipSectionsBefore = (targetSec) => {
      const targetIdx = targets.indexOf(targetSec);
      if (targetIdx <= 0) return;
      for (let i = 0; i < targetIdx; i++) {
        const s = targets[i];
        io.unobserve(s);
        prepared.delete(s);
        const qi = queue.indexOf(s);
        if (qi >= 0) queue.splice(qi, 1);
        finishSection(s);
      }
    };

    const jumpToHash = (rawHash) => {
      const targetSec = resolveHashSection(rawHash);
      if (!targetSec) return;
      dispatchEvent(new CustomEvent('alcyo:hash-jump', { detail: { hash: rawHash } }));
      heroReady = true;
      jumpingToSec = targetSec;
      clearTimeout(jumpTimer);
      jumpTimer = setTimeout(() => {
        if (jumpingToSec === targetSec) {
          jumpingToSec = null;
          if (!doneSet.has(targetSec) && prepared.has(targetSec)) {
            io.unobserve(targetSec);
            enqueue(targetSec, true);
          }
        }
      }, 1000);
      skipSectionsBefore(targetSec);
      for (let i = queue.length - 1; i >= 0; i--) {
        const s = queue[i];
        if (s !== targetSec && !isInViewport(s)) {
          queue.splice(i, 1);
          prepared.delete(s);
          finishSection(s);
        }
      }
      if (activeAnim && activeSec && activeSec !== targetSec) {
        activeAnim.abort();
      }
      if (!doneSet.has(targetSec) && prepared.has(targetSec)) {
        if (isInViewport(targetSec)) {
          jumpingToSec = null;
          clearTimeout(jumpTimer);
          io.unobserve(targetSec);
          enqueue(targetSec, true);
        } else {
          io.observe(targetSec);
        }
      } else {
        jumpingToSec = null;
        clearTimeout(jumpTimer);
      }
    };

    const sweepPassed = () => {
      for (const [sec] of Array.from(prepared)) {
        const r = sec.getBoundingClientRect();
        if (r.bottom < 0) {
          io.unobserve(sec);
          prepared.delete(sec);
          finishSection(sec);
        }
      }
      for (let i = queue.length - 1; i >= 0; i--) {
        const s = queue[i];
        if (s.getBoundingClientRect().bottom < 0) {
          queue.splice(i, 1);
          prepared.delete(s);
          finishSection(s);
        }
      }
      if (activeSec && activeAnim && activeSec.getBoundingClientRect().bottom < -40) {
        activeAnim.abort();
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

    if (!loaderReady) {
      const onLoader = () => {
        if (loaderReady) return;
        loaderReady = true;
        pumpQueue();
      };
      addEventListener('alcyo:loader-done', onLoader, { once: true });
      setTimeout(onLoader, 950);
    }

    if (!heroReady) {
      const ready = () => {
        if (heroReady) return;
        heroReady = true;
        pumpQueue();
      };
      addEventListener('alcyo:hero-done', ready, { once: true });
      setTimeout(ready, 2400);
    }

    if (location.hash) jumpToHash(location.hash);

    addEventListener('scroll', sweepPassed, { passive: true });
    addEventListener('hashchange', () => {
      sweepPassed();
      jumpToHash(location.hash);
    }, { passive: true });
    document.addEventListener('click', (e) => {
      const a = e.target.closest && e.target.closest('a[href*="#"]');
      if (!a || a.target === '_blank' || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      let url;
      try { url = new URL(a.href, location.href); } catch { return; }
      if (url.origin !== location.origin || url.pathname !== location.pathname || !url.hash) return;
      jumpToHash(url.hash);
    });

    reduced.addEventListener('change', e => {
      if (e.matches) {
        io.disconnect();
        document.querySelectorAll('.ad-sec-fx').forEach(el => el.remove());
        document.querySelectorAll('.ad-fx-host').forEach(el => el.classList.remove('ad-fx-host'));
        document.querySelectorAll('.ad-sec-wait').forEach(sec => finishSection(sec));
        html.classList.add('ad-done');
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
