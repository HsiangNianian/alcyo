/* The "How it works" figures; interactive playback with reduced-motion & visibility hygiene. */
(() => {
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const isStill = () => reduced.matches || document.documentElement.classList.contains('still');

  const relay = document.querySelector('[data-relay]');
  if (relay) {
    const D = JSON.parse(relay.querySelector('script[type="application/json"]').textContent);
    const stops = [...relay.querySelectorAll('.stop')];
    const nodes = [...relay.querySelectorAll('.nd')];
    const vigs = stops.map(s => s.querySelector('.vig'));
    const tok = relay.querySelector('.tok');
    const ghost = relay.querySelector('.ghost');
    const capPath = relay.querySelector('.lane.cap');
    const lanes = [...relay.querySelectorAll('.lane')];
    const labels = [...relay.querySelectorAll('.lane-l')];
    const panel = relay.querySelector('.panel-in');
    const btn = relay.querySelector('.ctl');
    const btnLabel = btn.querySelector('span');
    const details = new Map();
    for (const el of relay.querySelectorAll('.stop .h-more[data-d]')) {
      details.set(el.dataset.d, el.innerHTML);
    }
    const narrow = matchMedia('(max-width: 860px)');
    const X = i => 100 + 200 * i;
    const cl = v => Math.max(0, Math.min(1, v));
    const ease = v => (v < .5 ? 2 * v * v : 1 - (-2 * v + 2) ** 2 / 2);
    const capLen = capPath ? capPath.getTotalLength() : 0;
    let t = D.end, playing = !isStill(), inView = false, pick = null, shown = null, last = 0, raf = 0;

    function tokenX(time) {
      const S = D.stages;
      if (time <= S[0][1]) return X(0) - 40 * (1 - cl(time / S[0][1]));
      for (let i = 0; i < S.length; i++) {
        if (time <= S[i][2]) return X(i);
        if (i + 1 < S.length && time < S[i + 1][1]) {
          return X(i) + 200 * ease((time - S[i][2]) / (S[i + 1][1] - S[i][2]));
        }
      }
      return X(S.length - 1);
    }

    function activeStage(time) {
      let a = -1;
      D.stages.forEach((s, i) => { if (time >= s[1] - .25) a = i; });
      return a;
    }

    function show(key) {
      if (key === shown) return;
      shown = key;
      panel.innerHTML = details.get(key) || '';
      panel.style.animation = 'none';
      panel.offsetWidth;
      panel.style.animation = '';
    }

    function draw() {
      relay.style.setProperty('--t', t.toFixed(3));
      const x = tokenX(t), a = activeStage(t);
      tok.setAttribute('transform', `translate(${x.toFixed(1)} 44)`);
      relay.style.setProperty('--x', cl((x - 56) / 1094).toFixed(4));
      stops.forEach((s, i) => {
        const [, A, B] = D.stages[i];
        vigs[i].style.setProperty('--k', cl((t - A) / (B - A)).toFixed(3));
        const on = i === a && t < D.stages[i][2] + .3;
        const done = t > B;
        s.classList.toggle('on', on);
        s.classList.toggle('done', done && !on);
        nodes[i].classList.toggle('on', on);
        nodes[i].classList.toggle('done', done || on);
      });
      if (capPath && capLen) {
        const g = cl((t - D.ghost[0]) / (D.ghost[1] - D.ghost[0]));
        const p = capPath.getPointAtLength(ease(g) * capLen);
        ghost.setAttribute('transform', `translate(${p.x.toFixed(1)} ${p.y.toFixed(1)})`);
      }
      ghost.style.opacity = t > D.ghost[0] && t < D.stages[4][1] + .4 ? 1 : 0;
      for (const l of lanes) {
        const w = D.lanes[l.dataset.d];
        l.classList.toggle('live', !!w && l.classList.contains('flow') && t > w[0] && t < w[1]);
      }
      if (!pick) show(a < 0 ? D.stages[0][0] : D.stages[a][0]);
    }

    function stopLoop() {
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
      last = 0;
    }

    function frame(now) {
      if (!inView || document.hidden || !playing || pick) {
        stopLoop();
        return;
      }
      const dt = last ? Math.min(.05, (now - last) / 1000) : 0;
      last = now;
      t += dt;
      if (t > D.cycle) t = 0;
      draw();
      raf = requestAnimationFrame(frame);
    }

    function syncLoop() {
      if (inView && !document.hidden && playing && !pick) {
        if (!raf) raf = requestAnimationFrame(frame);
      } else {
        stopLoop();
      }
    }

    function setPlaying(on) {
      playing = on;
      relay.classList.toggle('paused', !on);
      btn.setAttribute('aria-pressed', String(!on));
      btnLabel.textContent = on ? 'Pause' : 'Play';
      syncLoop();
    }

    function choose(key) {
      pick = key;
      relay.classList.add('pick');
      stops.forEach(s => s.classList.toggle('pk', s.dataset.d === key || s.dataset.lane === key));
      lanes.forEach(l => l.classList.toggle('pk', l.dataset.d === key));
      labels.forEach(l => l.classList.toggle('lit', l.dataset.d === key));
      const i = D.stages.findIndex(s => s[0] === key);
      if (i >= 0) t = D.stages[i][2] - .02;
      else if (D.lanes[key]) t = D.lanes[key][2];
      shown = null;
      show(key);
      draw();
      syncLoop();
    }

    function release() {
      if (!pick) return;
      pick = null;
      relay.classList.remove('pick');
      relay.querySelectorAll('.pk,.lit').forEach(e => e.classList.remove('pk', 'lit'));
      syncLoop();
    }

    for (const s of stops) {
      const b = s.querySelector('.stop-b');
      s.addEventListener('pointerenter', e => e.pointerType === 'mouse' && choose(s.dataset.d));
      s.addEventListener('pointerleave', e => e.pointerType === 'mouse' && release());
      b.addEventListener('focus', () => choose(s.dataset.d));
      b.addEventListener('blur', release);
      s.addEventListener('click', () => {
        if (narrow.matches) {
          const open = s.classList.toggle('open');
          b.setAttribute('aria-expanded', String(open));
        } else {
          choose(s.dataset.d);
        }
      });
    }
    for (const l of labels) {
      l.addEventListener('pointerenter', () => choose(l.dataset.d));
      l.addEventListener('pointerleave', release);
      l.addEventListener('focus', () => choose(l.dataset.d));
      l.addEventListener('blur', release);
      l.addEventListener('keydown', e => {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); choose(l.dataset.d); }
      });
    }
    relay.addEventListener('keydown', e => {
      if (e.key === 'Escape') release();
    });
    btn.addEventListener('click', () => setPlaying(!playing));

    if ('IntersectionObserver' in window) {
      new IntersectionObserver(entries => {
        inView = entries[0].isIntersecting;
        syncLoop();
      }, {threshold: .25}).observe(relay);
    } else {
      inView = true;
    }
    document.addEventListener('visibilitychange', syncLoop);
    reduced.addEventListener('change', e => { if (e.matches) setPlaying(false); });
    if (isStill()) {
      playing = false;
      relay.classList.add('paused');
      btn.setAttribute('aria-pressed', 'true');
      btnLabel.textContent = 'Play';
    } else {
      t = 0;
    }
    draw();
  }

  const score = document.querySelector('[data-score]');
  if (score) {
    const D = JSON.parse(score.querySelector('script[type="application/json"]').textContent);
    const rows = [...score.querySelectorAll('.row')];
    const story = [...score.querySelectorAll('.story li')];
    const scrub = score.querySelector('.scrub');
    const btn = score.querySelector('.ctl');
    const btnLabel = btn.querySelector('span');
    const read = score.querySelector('.tread');
    const pickIn = score.querySelector('.pick-in');
    const details = new Map();
    for (const el of score.querySelectorAll('.row .h-more[data-d]')) {
      details.set(el.dataset.d, el.innerHTML);
    }
    const canHover = matchMedia('(hover: hover)');
    const busy = {
      listen: [.2, 3],
      cut: [3, 3.6],
      who: [.2, 3],
      captions: [1.1, 3.72],
      read: [3.45, 3.72],
      name: [3.55, 3.8],
      draw: [3.72, 6],
    };
    let t = D.end, playing = !isStill(), inView = false, pick = null, hold = 0, last = 0, dragging = false, raf = 0;

    function draw() {
      score.style.setProperty('--t', t.toFixed(3));
      scrub.value = t;
      scrub.setAttribute('aria-valuetext', t.toFixed(1) + ' seconds');
      read.textContent = t.toFixed(1);
      rows.forEach(r => {
        const w = busy[r.dataset.d];
        r.classList.toggle('on', !!w && t >= w[0] && t <= w[1] + .1);
      });
      let c = 0;
      story.forEach((s, i) => { if (t >= +s.dataset.at) c = i; });
      story.forEach((s, i) => s.classList.toggle('cur', i === c));
    }

    function stopLoop() {
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
      last = 0;
    }

    function frame(now) {
      if (!inView || document.hidden || !playing || pick || dragging) {
        stopLoop();
        return;
      }
      const dt = last ? Math.min(.05, (now - last) / 1000) : 0;
      last = now;
      if (t >= D.T) {
        hold += dt;
        if (hold > D.hold) { t = 0; hold = 0; draw(); }
      } else {
        t = Math.min(D.T, t + dt * D.speed);
        draw();
      }
      raf = requestAnimationFrame(frame);
    }

    function syncLoop() {
      if (inView && !document.hidden && playing && !pick && !dragging) {
        if (!raf) raf = requestAnimationFrame(frame);
      } else {
        stopLoop();
      }
    }

    function setPlaying(on) {
      playing = on;
      if (on && t >= D.T) { t = 0; hold = 0; }
      score.classList.toggle('paused', !on);
      btn.setAttribute('aria-pressed', String(!on));
      btnLabel.textContent = on ? 'Pause' : 'Play';
      syncLoop();
    }

    function choose(key) {
      pick = key;
      score.classList.add('pick');
      rows.forEach(r => r.classList.toggle('pk', r.dataset.d === key));
      pickIn.innerHTML = details.get(key) || '';
      pickIn.style.animation = 'none';
      pickIn.offsetWidth;
      pickIn.style.animation = '';
      t = D.seek[key] ?? t;
      hold = 0;
      draw();
      syncLoop();
    }

    function release() {
      if (!pick) return;
      pick = null;
      score.classList.remove('pick');
      rows.forEach(r => r.classList.remove('pk'));
      syncLoop();
    }

    for (const r of rows) {
      const b = r.querySelector('.lab');
      r.addEventListener('pointerenter', e => e.pointerType === 'mouse' && choose(r.dataset.d));
      r.addEventListener('pointerleave', e => e.pointerType === 'mouse' && release());
      b.addEventListener('focus', () => choose(r.dataset.d));
      b.addEventListener('blur', release);
      b.addEventListener('click', () => (pick === r.dataset.d && !canHover.matches ? release() : choose(r.dataset.d)));
    }
    score.addEventListener('keydown', e => {
      if (e.key === 'Escape') release();
    });
    scrub.addEventListener('input', () => {
      t = +scrub.value;
      hold = 0;
      draw();
    });
    scrub.addEventListener('pointerdown', () => { dragging = true; syncLoop(); });
    const endDrag = () => {
      if (!dragging) return;
      dragging = false;
      syncLoop();
    };
    addEventListener('pointerup', endDrag, {passive: true});
    addEventListener('pointercancel', endDrag, {passive: true});
    scrub.addEventListener('focus', () => { dragging = true; syncLoop(); });
    scrub.addEventListener('blur', endDrag);
    btn.addEventListener('click', () => setPlaying(!playing));

    if ('IntersectionObserver' in window) {
      new IntersectionObserver(entries => {
        inView = entries[0].isIntersecting;
        syncLoop();
      }, {threshold: .25}).observe(score);
    } else {
      inView = true;
    }
    document.addEventListener('visibilitychange', syncLoop);
    reduced.addEventListener('change', e => { if (e.matches) setPlaying(false); });
    if (isStill()) {
      playing = false;
      score.classList.add('paused');
      btn.setAttribute('aria-pressed', 'true');
      btnLabel.textContent = 'Play';
    } else {
      t = 0;
    }
    draw();
  }
})();
