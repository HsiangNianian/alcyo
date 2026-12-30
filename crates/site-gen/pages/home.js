(() => {
  const I18N = {
    en: {
      retryAudio: 'Retry audio', loadErr: 'Error',
      boxNames: ['Beta', 'Launch'], joiner: ' + ', starred: s => s + ' starred', drawAround: 'Draw around the text',
      pinned: 'Pinned to board', selected: 'Selected', pinCount: n => n + ' pinned',
      textOnly: 'Text only', zeroUploaded: '0 B uploaded',
      eggLines: ['★ Ship v1.0 this Friday', '□ Ana takes the launch post', 'Beta → Feedback → Launch'],
      speakers: ['Ana', 'Ben', 'Lin'],
    },
    'zh-CN': {
      retryAudio: '重试播放', loadErr: '加载失败',
      boxNames: ['内测', '发布'], joiner: '和', starred: s => s + '已标星', drawAround: '试着把文字圈在里面',
      pinned: '已钉到白板', selected: '已选中', pinCount: n => '已钉 ' + n + ' 张',
      textOnly: '仅发送文字', zeroUploaded: '上传 0 B',
      eggLines: ['★ 周五前发布 v1.0', '□ 林芳负责发布说明', '内测 → 反馈 → 正式发布'],
      speakers: ['林芳', '周明', '佐藤'],
    },
    'zh-TW': {
      retryAudio: '重試播放', loadErr: '載入失敗',
      boxNames: ['內測', '發布'], joiner: '和', starred: s => s + '已標星', drawAround: '試著把文字圈在裡面',
      pinned: '已釘到白板', selected: '已選取', pinCount: n => '已釘 ' + n + ' 張',
      textOnly: '僅傳送文字', zeroUploaded: '上傳 0 B',
      eggLines: ['★ 週五前發布 v1.0', '□ 林芳負責發布說明', '內測 → 回饋 → 正式發布'],
      speakers: ['林芳', '周明', '佐藤'],
    },
    es: {
      retryAudio: 'Reintentar audio', loadErr: 'Error',
      boxNames: ['Beta', 'Lanzamiento'], joiner: ' + ', starred: s => s + ' destacado', drawAround: 'Rodea el texto con un círculo',
      pinned: 'Fijado a la pizarra', selected: 'Seleccionado', pinCount: n => n + ' fijado',
      textOnly: 'Solo texto', zeroUploaded: '0 B subidos',
      eggLines: ['★ Publicar v1.0 este viernes', '□ Ana escribe la nota', 'Beta → Opiniones → Lanzamiento'],
      speakers: ['Ana', 'Diego', 'Lucía'],
    },
    ja: {
      retryAudio: '再生を再試行', loadErr: 'エラー',
      boxNames: ['ベータ', '公開'], joiner: 'と', starred: s => s + ' に星を付けました', drawAround: '文字を囲んでみてください',
      pinned: 'ボードに固定済み', selected: '選択中', pinCount: n => n + ' 件固定',
      textOnly: 'テキストのみ', zeroUploaded: '送信 0 B',
      eggLines: ['★ 今週金曜に v1.0 を公開', '□ 佐藤が告知記事を担当', 'ベータ → フィードバック → 公開'],
      speakers: ['佐藤', '鈴木', '田中'],
    },
    ko: {
      retryAudio: '오디오 다시 시도', loadErr: '오류',
      boxNames: ['베타', '출시'], joiner: ' + ', starred: s => s + ' 별표됨', drawAround: '텍스트 주변을 둘러 그려 보세요',
      pinned: '보드에 고정됨', selected: '선택됨', pinCount: n => n + '개 고정',
      textOnly: '텍스트만 전송', zeroUploaded: '업로드 0 B',
      eggLines: ['★ 이번 주 금요일 v1.0 출시', '□ 민수가 출시 공지 작성', '베타 → 피드백 → 출시'],
      speakers: ['민수', '지은', '현우'],
    },
    fr: {
      retryAudio: 'Réessayer l’audio', loadErr: 'Erreur',
      boxNames: ['Bêta', 'Lancement'], joiner: ' + ', starred: s => s + ' marqué', drawAround: 'Entourez le texte',
      pinned: 'Épinglé au tableau', selected: 'Sélectionné', pinCount: n => n + ' épinglé',
      textOnly: 'Texte seul', zeroUploaded: '0 B envoyé',
      eggLines: ['★ Sortie v1.0 ce vendredi', '□ Ana rédige l’annonce', 'Bêta → Retours → Lancement'],
      speakers: ['Ana', 'Hugo', 'Camille'],
    },
    de: {
      retryAudio: 'Audio erneut testen', loadErr: 'Fehler',
      boxNames: ['Beta', 'Launch'], joiner: ' + ', starred: s => s + ' markiert', drawAround: 'Text einkreisen',
      pinned: 'Auf Tafel gepinnt', selected: 'Ausgewählt', pinCount: n => n + ' gepinnt',
      textOnly: 'Nur Text', zeroUploaded: '0 B hochgeladen',
      eggLines: ['★ v1.0 diesen Freitag', '□ Ana schreibt den Beitrag', 'Beta → Feedback → Launch'],
      speakers: ['Ana', 'Lukas', 'Mia'],
    },
    pt: {
      retryAudio: 'Tentar áudio novamente', loadErr: 'Erro',
      boxNames: ['Beta', 'Lançamento'], joiner: ' + ', starred: s => s + ' marcado', drawAround: 'Contorne o texto',
      pinned: 'Fixado no quadro', selected: 'Selecionado', pinCount: n => n + ' fixado',
      textOnly: 'Apenas texto', zeroUploaded: '0 B enviados',
      eggLines: ['★ Lançar v1.0 sexta-feira', '□ Ana cuida do anúncio', 'Beta → Feedback → Lançamento'],
      speakers: ['Ana', 'Lucas', 'Sofia'],
    },
    it: {
      retryAudio: 'Riprova audio', loadErr: 'Errore',
      boxNames: ['Beta', 'Lancio'], joiner: ' + ', starred: s => s + ' evidenziato', drawAround: 'Cerchia il testo',
      pinned: 'Fissato alla lavagna', selected: 'Selezionato', pinCount: n => n + ' fissato',
      textOnly: 'Solo testo', zeroUploaded: '0 B inviati',
      eggLines: ['★ Rilascio v1.0 venerdì', '□ Ana scrive il post', 'Beta → Feedback → Lancio'],
      speakers: ['Ana', 'Marco', 'Giulia'],
    },
    ru: {
      retryAudio: 'Повторить аудио', loadErr: 'Ошибка',
      boxNames: ['Бета', 'Релиз'], joiner: ' + ', starred: s => s + ' отмечено', drawAround: 'Обведите текст',
      pinned: 'Закреплено на доске', selected: 'Выбрано', pinCount: n => 'Закреплено: ' + n,
      textOnly: 'Только текст', zeroUploaded: 'Загружено 0 B',
      eggLines: ['★ Выпустить v1.0 в пятницу', '□ Анна пишет анонс', 'Бета → Отзывы → Релиз'],
      speakers: ['Анна', 'Иван', 'Ольга'],
    },
  };
  const t = I18N[document.documentElement.lang] || I18N.en;
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const still = document.documentElement.classList.contains('still');
  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => root.querySelectorAll(sel);
  const instantOrSmooth = () => (reduced.matches ? 'instant' : 'smooth');

  // Product-signature whiteboard drafting hero entrance (warm ink frames + multi-speaker pen nibs).
  (function runWhiteboardDraft() {
    const html = document.documentElement;
    if (still || reduced.matches || innerWidth < 680 || !html.classList.contains('ad-draft')) {
      html.classList.remove('ad-draft');
      return;
    }
    const hero = $('.hero');
    if (!hero) {
      html.classList.remove('ad-draft');
      return;
    }
    let started = false, cleaned = false;
    const cleanup = () => {
      if (cleaned) return;
      cleaned = true;
      hero.querySelectorAll('.ad-stage').forEach(el => el.remove());
      hero.querySelectorAll('.ad-inked').forEach(el => el.classList.remove('ad-inked'));
      html.classList.remove('ad-draft');
    };
    const failsafe = setTimeout(cleanup, 2200);

    const start = () => {
      if (started || cleaned) return;
      started = true;
      const hr = hero.getBoundingClientRect();
      const specs = [
        { sel: 'h1.display', op: 'T', pen: 0, wave: 1, accent: true },
        { sel: '.ver-pill', op: '·', pen: 1, wave: 1 },
        { sel: '.sub', op: '“', pen: 2, wave: 1 },
        { sel: '.hero-live', op: '■', pen: 0, wave: 2, accent: true },
        { sel: '#get-hero', op: '□', pen: 1, wave: 2 },
        { sel: '.spec-strip', op: '◇', pen: 2, wave: 2 },
      ];
      const extras = ['.checks', '.hero-fine'].map(s => hero.querySelector(s)).filter(Boolean);
      const targets = specs.map(sp => {
        const el = hero.querySelector(sp.sel);
        if (!el) return null;
        const r = el.getBoundingClientRect();
        if (r.width < 12 || r.height < 12) return null;
        return { ...sp, el, x: Math.round(r.left - hr.left), y: Math.round(r.top - hr.top), w: Math.round(r.width), h: Math.round(r.height) };
      }).filter(Boolean);
      if (!targets.length) {
        clearTimeout(failsafe);
        cleanup();
        return;
      }

      const stage = document.createElement('div');
      stage.className = 'ad-stage';
      stage.setAttribute('aria-hidden', 'true');
      const ns = 'http://www.w3.org/2000/svg';
      const mkSvg = (tag, attrs) => {
        const el = document.createElementNS(ns, tag);
        for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
        return el;
      };
      const sketchPath = (w, h, seed) => {
        const p = 6, W = w + 12, H = h + 12, b = (seed % 2 ? 1 : -1) * 1.6;
        return `M${p} ${p + 0.6} Q${W / 2} ${p - b} ${W - p} ${p - 0.5} Q${W - p + b} ${H / 2} ${W - p - 0.6} ${H - p} Q${W / 2} ${H - p + b} ${p} ${H - p - 0.4} Q${p - b} ${H / 2} ${p} ${p + 0.6}`;
      };

      targets.forEach((item, i) => {
        const box = document.createElement('div');
        box.className = 'ad-box' + (item.accent ? ' is-accent' : '') + (item.tagBottom ? ' tag-bottom' : '');
        box.style.cssText = `left:${item.x}px;top:${item.y}px;width:${item.w}px;height:${item.h}px`;

        const svg = mkSvg('svg', { class: 'ad-svg', viewBox: `0 0 ${item.w + 12} ${item.h + 12}` });
        svg.append(mkSvg('path', { class: 'ad-stroke', pathLength: '100', d: sketchPath(item.w, item.h, i) }));
        const cg = mkSvg('g', { class: 'ad-corners', fill: item.accent ? '#dc4420' : '#948b80' });
        for (const [cx, cy] of [[6, 6], [item.w + 6, 6], [item.w + 6, item.h + 6], [6, item.h + 6]]) {
          cg.append(mkSvg('circle', { cx, cy, r: '2.1' }));
        }
        svg.append(cg);
        box.append(svg);

        const tag = document.createElement('div');
        tag.className = 'ad-tag';
        tag.textContent = `${item.op} · ${item.w} × ${item.h}`;
        box.append(tag);

        const tick = mkSvg('svg', { class: 'ad-tick', viewBox: '0 0 16 16' });
        tick.append(mkSvg('path', { d: 'M3.5 8.5 6.5 11.5 12.5 4.8', fill: 'none', stroke: '#dc4420', 'stroke-width': '2', 'stroke-linecap': 'round', 'stroke-linejoin': 'round' }));
        box.append(tick);

        item.box = box;
        stage.append(box);
      });

      const nibPath = 'M2.5 2.5 14.5 7.4 9.5 9.6 7.4 14.6Z';
      const pens = (t.speakers || ['Ana', 'Ben', 'Lin']).slice(0, 3).map((name, i) => {
        const pen = document.createElement('div');
        pen.className = `ad-pen ad-pen--${i}`;
        const svg = mkSvg('svg', { viewBox: '0 0 18 18' });
        svg.append(mkSvg('path', { d: nibPath, fill: 'currentColor', stroke: '#fff', 'stroke-width': '1.3', 'stroke-linejoin': 'round' }));
        const label = document.createElement('span');
        label.textContent = name;
        pen.append(svg, label);
        stage.append(pen);
        return pen;
      });
      const placePen = (pen, x, y) => {
        pen.style.setProperty('--px', Math.round(x) + 'px');
        pen.style.setProperty('--py', Math.round(y) + 'px');
      };

      const w1 = targets.filter(it => it.wave === 1);
      const w2 = targets.filter(it => it.wave === 2);
      w1.forEach(it => {
        const pen = pens[it.pen];
        if (pen) placePen(pen, it.x - 10, it.y - 8);
      });
      hero.append(stage);

      setTimeout(() => {
        w1.forEach(it => {
          it.box.classList.add('is-drawn');
          const pen = pens[it.pen];
          if (pen) {
            pen.classList.add('is-on');
            placePen(pen, it.x + it.w + 4, it.y + it.h + 2);
          }
        });
      }, 24);
      setTimeout(() => {
        w1.forEach(it => {
          it.el.classList.add('ad-inked');
          it.box.classList.add('is-settled');
        });
      }, 290);
      setTimeout(() => {
        w2.forEach(it => {
          it.box.classList.add('is-drawn');
          const pen = pens[it.pen];
          if (pen) {
            pen.classList.add('is-on');
            placePen(pen, it.x + it.w - 18, it.y + Math.min(it.h + 2, 160));
          }
        });
      }, 420);
      setTimeout(() => {
        w2.forEach(it => {
          it.el.classList.add('ad-inked');
          it.box.classList.add('is-settled');
        });
        extras.forEach(el => el.classList.add('ad-inked'));
      }, 720);
      setTimeout(() => {
        stage.classList.add('is-out');
        pens.forEach(pen => pen.classList.remove('is-on'));
        stage.addEventListener('transitionend', () => { clearTimeout(failsafe); cleanup(); }, { once: true });
        setTimeout(() => { clearTimeout(failsafe); cleanup(); }, 460);
      }, 1140);
    };

    if (window.__alcyoLoaderDone) {
      requestAnimationFrame(start);
    } else {
      addEventListener('alcyo:loader-done', () => requestAnimationFrame(start), { once: true });
      setTimeout(start, 950);
    }
  })();

  // Scroll reveals: immediately show elements in view, reduced-motion, or on WASM failure.
  const reveal = document.querySelectorAll('[data-reveal]');
  const revealAll = () => reveal.forEach(el => el.classList.add('in'));
  if (still || reduced.matches || !('IntersectionObserver' in window)) {
    revealAll();
  } else {
    const observer = new IntersectionObserver(entries => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        entry.target.classList.add('in');
        observer.unobserve(entry.target);
      }
    }, {rootMargin: '0px 0px -4% 0px'});
    for (const el of reveal) {
      if (el.getBoundingClientRect().top < innerHeight) el.classList.add('in');
      else observer.observe(el);
    }
    addEventListener('TrunkApplicationStartupFailed', revealAll, {once: true});
    reduced.addEventListener('change', e => {
      if (e.matches) {
        observer.disconnect();
        revealAll();
      }
    });
  }

  // Segmented [role="group"] button helper with roving Arrow / Home / End keys.
  function choices(selector, select) {
    const buttons = Array.from($$(selector));
    buttons.forEach((button, index) => {
      button.addEventListener('click', () => {
        for (const other of buttons) other.setAttribute('aria-pressed', String(button === other));
        select(button.dataset);
      });
      button.addEventListener('keydown', e => {
        const len = buttons.length;
        let next = -1;
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (index + 1) % len;
        else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (index - 1 + len) % len;
        else if (e.key === 'Home') next = 0;
        else if (e.key === 'End') next = len - 1;
        if (next < 0) return;
        e.preventDefault();
        buttons[next].focus({preventScroll: true});
        buttons[next].click();
      });
    });
  }

  // iPad image fade-in and light/dark mode toggle.
  $$('.ipad img').forEach(img => {
    const show = () => img.classList.add('ld');
    if (img.complete && img.naturalWidth) show();
    else {
      img.addEventListener('load', show, {once: true});
      img.addEventListener('error', show, {once: true});
    }
  });
  const ipadCard = $('.ipad-card');
  const shotLight = $('.shot-light');
  const shotDark = $('.shot-dark');
  choices('.ipad-mode button', ({mode}) => {
    const isDark = mode === 'dark';
    ipadCard.classList.toggle('is-dark', isDark);
    shotLight.setAttribute('aria-hidden', String(isDark));
    shotDark.setAttribute('aria-hidden', String(!isDark));
  });

  // Ecosystem filter tabs.
  const ecoCards = $$('.eco-card');
  choices('.eco-tabs button', ({eco}) => {
    for (const card of ecoCards) {
      card.classList.toggle('is-hidden', eco !== 'all' && eco !== card.dataset.cat);
    }
  });

  // One recording and one clock for both players. Cues follow the excerpts in assets/demos.
  const audio = $('#hero-audio');
  const hero = $('.playground');
  const devices = $('.devices', hero);
  const play = $('#hero-audio-btn');
  const playLabel = $('.ab-tx', play);
  const playTime = $('.ab-tm', play);
  const replay = $('.rbar .play');
  const seek = $('.rbar .wf');
  const back = $('.pg-back', hero);
  const notes = $('.clip-board');
  const clipTime = $('.clip-time');
  const caption = $('#clip-cap');
  const equalizer = $$('.ab-eq i', play);
  const clip = notes.cloneNode(true);
  $('.pg-stage', hero).append(clip);
  const cues = Array.from($$('[data-at]'), el => ({
    el,
    at: Number(el.dataset.at),
    nextAt: el.nextElementSibling ? Number(el.nextElementSibling.dataset.at) : Infinity,
  }));
  const end = Number(seek.max);
  const eqBins = [2, 5, 9, 14, 20];
  let context, analyser, levels, meterFrame = 0, lastStamp = '';

  function meter() {
    if (!analyser || audio.paused || reduced.matches) {
      meterFrame = 0;
      return;
    }
    analyser.getByteFrequencyData(levels);
    equalizer.forEach((bar, i) => bar.style.setProperty('--lv', .22 + levels[eqBins[i]] / 327));
    meterFrame = requestAnimationFrame(meter);
  }

  function showClip(show) {
    hero.classList.toggle('is-replaying', show);
    if (devices) devices.inert = show;
    back.hidden = !show;
    caption.textContent = notes.getAttribute('aria-label') || '';
  }

  function sync(rawTime) {
    const time = Math.max(0, Math.min(end, rawTime));
    const seconds = time >= end ? Math.ceil(end) : Math.floor(time);
    const stamp = '0:' + String(seconds).padStart(2, '0');
    if (stamp !== lastStamp) {
      lastStamp = stamp;
      clipTime.textContent = playTime.textContent = stamp;
      seek.setAttribute('aria-valuetext', stamp);
    }
    seek.value = time;
    seek.style.setProperty('--played', (100 * time / end) + '%');
    for (const cue of cues) {
      const written = time >= cue.at;
      cue.el.classList.toggle('written', written);
      cue.el.classList.toggle('current', written && time < cue.nextAt);
    }
  }

  function setPlaying(on) {
    for (const button of [play, replay]) {
      button.classList.toggle('playing', on);
      button.setAttribute('aria-pressed', String(on));
    }
    playLabel.textContent = on ? playLabel.dataset.pause : playLabel.dataset.play;
    cancelAnimationFrame(meterFrame);
    meterFrame = 0;
    if (on && !reduced.matches) meter();
  }

  function exitReplay() {
    audio.pause();
    audio.currentTime = 0;
    showClip(false);
    notes.classList.remove('started');
    sync(0);
    play.focus({preventScroll: true});
  }

  async function toggle() {
    if (!audio.paused) return audio.pause();
    if (!context && !reduced.matches) {
      try {
        const AudioCtx = window.AudioContext || window.webkitAudioContext;
        if (AudioCtx) {
          context = new AudioCtx();
          analyser = context.createAnalyser();
          analyser.fftSize = 64;
          levels = new Uint8Array(analyser.frequencyBinCount);
          context.createMediaElementSource(audio).connect(analyser).connect(context.destination);
        }
      } catch {
        analyser = null;
        play.dataset.fallback = '1';
      }
    }
    if (context?.state === 'suspended') context.resume().catch(() => {});
    if (audio.currentTime >= end) audio.currentTime = 0;
    try {
      await audio.play();
    } catch (error) {
      if (error.name === 'AbortError') return;
      setPlaying(false);
      showClip(false);
      playLabel.textContent = t.retryAudio;
      clipTime.textContent = t.loadErr;
    }
  }

  play.addEventListener('click', toggle);
  replay.addEventListener('click', toggle);
  audio.addEventListener('play', () => {
    notes.classList.add('started');
    showClip(true);
    setPlaying(true);
  });
  audio.addEventListener('pause', () => setPlaying(false));
  audio.addEventListener('ended', () => {
    setPlaying(false);
    showClip(false);
    sync(end);
  });
  audio.addEventListener('timeupdate', () => {
    if (audio.currentTime >= end && !audio.paused) {
      audio.pause();
      showClip(false);
    }
    sync(audio.currentTime);
  });
  seek.addEventListener('input', () => {
    notes.classList.add('started');
    if (audio.networkState === HTMLMediaElement.NETWORK_EMPTY) audio.load();
    audio.currentTime = seek.valueAsNumber;
    sync(seek.valueAsNumber);
  });
  back.addEventListener('click', exitReplay);
  reduced.addEventListener('change', e => {
    if (e.matches && meterFrame) {
      cancelAnimationFrame(meterFrame);
      meterFrame = 0;
    }
  });
  sync(0);

  // Test the actual ink path against the two box centres on the 400 × 240 board.
  const pad = $('#loop-pad');
  const ink = $('.user-loop', pad);
  const stars = $$('text', pad);
  const reply = $('#loop-reply');
  const hint = $('#loop-hint');
  const hintText = $('span', hint);
  const boxNames = t.boxNames;
  let drawing = false, points = [], lastPoint = '';

  function clearLoop() {
    drawing = false;
    points = [];
    lastPoint = '';
    ink.setAttribute('d', '');
    pad.classList.remove('marked');
    stars.forEach(star => star.classList.remove('on'));
    reply.classList.remove('show');
    reply.textContent = '';
    hintText.textContent = hint.dataset.idle;
  }

  function finishLoop() {
    drawing = false;
    const d = ink.getAttribute('d');
    if (!d) return clearLoop();
    let len = 0;
    try { len = ink.getTotalLength(); } catch { return clearLoop(); }
    if (len < 20) return clearLoop();
    const hits = [95, 303].map(x => ink.isPointInFill(new DOMPoint(x, 113)));
    stars.forEach((star, i) => star.classList.toggle('on', hits[i]));
    const selected = boxNames.filter((_, i) => hits[i]).join(t.joiner);
    reply.textContent = selected ? t.starred(selected) : t.drawAround;
    reply.classList.add('show');
    hintText.textContent = hint.dataset.done;
  }

  function toBoardPoint(e) {
    const ctm = pad.getScreenCTM();
    if (!ctm) return null;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(ctm.inverse());
    return Math.round(p.x) + ' ' + Math.round(p.y);
  }

  pad.addEventListener('pointerdown', e => {
    if (e.button !== 0 || !e.isPrimary) return;
    const pt = toBoardPoint(e);
    if (!pt) return;
    pad.setPointerCapture(e.pointerId);
    clearLoop();
    drawing = true;
    points = ['M' + pt];
    lastPoint = pt;
    pad.classList.add('marked');
    ink.setAttribute('d', points[0]);
  });
  pad.addEventListener('pointermove', e => {
    if (!drawing || !e.isPrimary || !pad.hasPointerCapture(e.pointerId)) return;
    const pt = toBoardPoint(e);
    if (!pt || pt === lastPoint) return;
    lastPoint = pt;
    points.push('L' + pt);
    ink.setAttribute('d', points.join(''));
  });
  pad.addEventListener('pointerup', e => {
    if (drawing && e.isPrimary && pad.hasPointerCapture(e.pointerId)) finishLoop();
  });
  pad.addEventListener('pointercancel', clearLoop);
  pad.addEventListener('lostpointercapture', () => {
    if (drawing) finishLoop();
  });
  hint.addEventListener('click', () => {
    if (pad.classList.contains('marked')) return clearLoop();
    pad.classList.add('marked');
    ink.setAttribute('d', 'M225 112 C228 43 380 32 386 106 S239 205 222 115 Q219 91 239 80');
    finishLoop();
  });

  // Standalone Paper Studio: tints, dual margins, cross-refs, pin & jump-back.
  const studio = $('#paper-studio');
  const sheet = $('#paper-sheet');
  const refs = $$('[data-ref]', studio);
  const regions = $$('[data-region]', studio);
  const pin = $('#studio-pin-btn');
  const pinLabel = $('span', pin);
  const card = $('.pinned-card', studio);
  const pcQuote = $('.pc-quote', card);
  const pcBadge = $('.pc-badge', card);
  const pcSource = $('.pc-source', card);
  const slot = $('#pin-slot');
  const pinEmpty = $('.pin-empty', slot);
  const statusText = $('.paper-status span', studio);
  const pinCount = $('#wb-pin-count');
  let pinned = '', activeRefText = '';

  choices('[data-tint-btn]', ({tintBtn}) => {
    studio.dataset.tint = tintBtn;
  });
  for (const slider of $$('[data-margin]', studio)) {
    const out = slider.nextElementSibling;
    const resize = () => {
      studio.style.setProperty('--' + slider.dataset.margin, slider.value);
      out.value = slider.value + '%';
    };
    slider.addEventListener('input', resize);
    resize();
  }

  function pinState() {
    const same = pinned === sheet.dataset.activeRef;
    pin.setAttribute('aria-pressed', String(same));
    pinLabel.textContent = same ? pinLabel.dataset.done : pinLabel.dataset.idle;
    const state = same ? t.pinned : t.selected;
    statusText.textContent = activeRefText + ' · ' + state;
  }

  function pickRef(id, jump = true) {
    if (!id) return;
    sheet.dataset.activeRef = id;
    for (const ref of refs) {
      const active = ref.dataset.ref === id;
      ref.classList.toggle('is-active', active);
      ref.setAttribute('aria-pressed', String(active));
      if (active) activeRefText = ref.textContent;
    }
    regions.forEach(region => region.classList.toggle('is-hot', region.dataset.region === id));
    pinState();
    if (jump) {
      const target = document.getElementById('paper-' + id);
      if (target) {
        target.focus({preventScroll: true});
        target.scrollIntoView({block: 'nearest', behavior: instantOrSmooth()});
      }
    }
  }

  sheet.addEventListener('click', e => {
    const ref = e.target.closest('[data-ref]');
    if (ref) pickRef(ref.dataset.ref);
  });
  $('#side-note-link').addEventListener('click', () => pickRef('fig1'));
  pcSource.addEventListener('click', () => {
    if (pinned) pickRef(pinned);
  });
  pinEmpty.addEventListener('click', () => {
    pin.click();
    pcSource.focus({preventScroll: true});
  });
  pin.addEventListener('click', () => {
    pinned = pinned === sheet.dataset.activeRef ? '' : sheet.dataset.activeRef;
    const isPinned = !!pinned;
    studio.classList.toggle('is-pinned', isPinned);
    card.setAttribute('aria-hidden', String(!isPinned));
    pinCount.textContent = t.pinCount(Number(isPinned));
    if (isPinned) {
      const hot = $('.paper-region.is-hot', studio);
      if (hot) {
        const copy = hot.cloneNode(true);
        for (const attr of ['id', 'data-region', 'tabindex']) copy.removeAttribute(attr);
        copy.classList.remove('is-hot');
        pcQuote.replaceChildren(copy);
        pcBadge.textContent = activeRefText;
      }
      slot.scrollIntoView({block: 'nearest', behavior: instantOrSmooth()});
    }
    pinState();
  });
  pickRef(sheet.dataset.activeRef, false);

  // On-device vs BYOK pipeline telemetry toggle.
  const pipe = $('#pipe-card');
  const pipeBadgeText = $('#pipe-badge span', pipe);
  const metrics = $$('[data-remote]', pipe);
  metrics.forEach(el => { el.dataset.local = el.textContent; });
  choices('[data-pipe-btn]', ({pipeBtn}) => {
    const remote = pipeBtn === 'byok';
    pipe.dataset.mode = pipeBtn;
    metrics.forEach(el => { el.textContent = remote ? el.dataset.remote : el.dataset.local; });
    pipeBadgeText.textContent = remote ? t.textOnly : t.zeroUploaded;
  });

  // 4-stage clickable & scroll-linked pipeline (#anatomy).
  const stages = $('#scrolly-turn');
  const beats = Array.from($$('[data-step-btn]', stages));
  const tabs = Array.from($$('[data-step-dot]', stages));
  const panels = Array.from($$('[data-step-panel]', stages));
  const stepInd = $('#st-step-ind');
  const stageEl = $('.scrolly-stage', stages);
  const stageTotal = panels.length;

  function setStep(index) {
    stages.dataset.step = index;
    panels.forEach((panel, i) => {
      const on = index === i;
      panel.classList.toggle('is-active', on);
      panel.setAttribute('aria-hidden', String(!on));
      for (const button of [beats[i], tabs[i]]) {
        button.classList.toggle('is-active', on);
        button.setAttribute('aria-pressed', String(on));
      }
    });
    stepInd.textContent = (index + 1) + ' / ' + stageTotal;
  }

  let autoStep;
  if ('IntersectionObserver' in window && !reduced.matches && !still && innerWidth >= 900) {
    autoStep = new IntersectionObserver(entries => {
      for (const entry of entries) {
        if (entry.isIntersecting) setStep(Number(entry.target.dataset.stepBtn));
      }
    }, {rootMargin: '-43% 0px -53% 0px'});
    beats.forEach(button => autoStep.observe(button));
    reduced.addEventListener('change', e => {
      if (e.matches) autoStep.disconnect();
    });
  }
  for (const group of [beats, tabs]) {
    const len = group.length;
    group.forEach((button, i) => {
      button.addEventListener('click', () => {
        autoStep?.disconnect();
        setStep(i);
        if (innerWidth < 900 && group === beats) {
          stageEl.scrollIntoView({block: 'nearest', behavior: instantOrSmooth()});
        }
      });
      button.addEventListener('keydown', e => {
        let next = -1;
        if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') next = (i - 1 + len) % len;
        else if (e.key === 'ArrowDown' || e.key === 'ArrowRight') next = (i + 1) % len;
        else if (e.key === 'Home') next = 0;
        else if (e.key === 'End') next = len - 1;
        if (next < 0) return;
        e.preventDefault();
        group[next].focus({preventScroll: true});
        group[next].click();
      });
    });
  }
  setStep(0);

  // Horizontal capability gallery: spread the six stops over the available travel.
  const rail = $('#cap-rail');
  const runway = $('#cap-runway');
  const sticky = $('#cap-sticky');
  const viewport = $('#cap-viewport');
  const capControls = $('.cap-controls');
  const prev = $('#cap-prev');
  const next = $('#cap-next');
  const count = $('#cap-count');
  const progress = $('#cap-progress-bar');
  const cards = Array.from(rail.children);
  const last = cards.length - 1;
  let current = -1, distance = 0, vertical = false;

  function drawGallery() {
    const offset = vertical ? -runway.getBoundingClientRect().top : viewport.scrollLeft;
    const x = Math.max(0, Math.min(distance, offset));
    if (vertical) rail.style.transform = 'translateX(' + -x + 'px)';
    const index = distance ? Math.round(last * x / distance) : 0;
    prev.disabled = x < 1;
    next.disabled = distance - x < 1;
    if (index === current) return;
    current = index;
    cards.forEach((card, i) => card.classList.toggle('is-active', i === index));
    count.textContent = (index + 1) + ' / ' + cards.length;
    progress.style.transform = 'scaleX(' + (index + 1) / cards.length + ')';
  }

  let measureQueued = false;
  function measure() {
    measureQueued = false;
    vertical = getComputedStyle(sticky).position === 'sticky';
    const gutter = parseFloat(getComputedStyle(viewport).paddingLeft) || 0;
    distance = Math.max(
      0,
      vertical ? rail.scrollWidth - viewport.clientWidth + 2 * gutter
        : viewport.scrollWidth - viewport.clientWidth,
    );
    runway.style.height = vertical ? (sticky.offsetHeight + distance) + 'px' : '';
    if (!vertical) rail.style.transform = '';
    drawGallery();
  }
  function requestMeasure() {
    if (measureQueued) return;
    measureQueued = true;
    requestAnimationFrame(measure);
  }

  function go(index, behavior = instantOrSmooth()) {
    if (!distance) return;
    const dest = Math.max(0, Math.min(last, index)) * distance / last;
    if (vertical) scrollTo({top: scrollY + runway.getBoundingClientRect().top + dest, behavior});
    else viewport.scrollTo({left: dest, behavior});
  }

  prev.addEventListener('click', () => go(current - 1));
  next.addEventListener('click', () => go(current + 1));
  const onGalleryArrow = e => {
    if (e.target.matches('input, textarea, select')) return;
    if (e.key === 'ArrowLeft') { e.preventDefault(); go(current - 1); }
    else if (e.key === 'ArrowRight') { e.preventDefault(); go(current + 1); }
  };
  capControls?.addEventListener('keydown', onGalleryArrow);
  viewport.addEventListener('keydown', onGalleryArrow);
  rail.addEventListener('focusin', e => {
    if (!vertical || !e.target.matches(':focus-visible')) return;
    const rect = e.target.getBoundingClientRect();
    if (rect.left < 0 || rect.right > innerWidth) {
      const idx = cards.indexOf(e.target.closest('article'));
      if (idx >= 0) go(idx, 'instant');
    }
  });

  // Scroll-spy: single rAF-throttled scroll handler shared with horizontal gallery progress.
  const navLinks = Array.from($$('header.nav .links a[href*="#"]'));
  const spySections = Array.from($$('main > section'));
  let activeSection = null;
  function updateSpy() {
    let nextSection = '';
    if (scrollY >= Math.min(180, innerHeight * 0.25)) {
      const probe = innerHeight * 0.34;
      for (const sec of spySections) {
        const rect = sec.getBoundingClientRect();
        if (rect.top <= probe && rect.bottom > probe) {
          const id = sec.id;
          nextSection = (id === 'paper-studio-section' || id === 'away') ? 'features' : id;
          break;
        }
      }
    }
    if (nextSection === activeSection) return;
    activeSection = nextSection;
    for (const link of navLinks) {
      link.classList.toggle('cur', !!nextSection && link.hash === '#' + nextSection);
    }
  }

  let scrollQueued = false;
  function onScroll() {
    if (scrollQueued) return;
    scrollQueued = true;
    requestAnimationFrame(() => {
      scrollQueued = false;
      drawGallery();
      updateSpy();
    });
  }

  addEventListener('scroll', onScroll, {passive: true});
  viewport.addEventListener('scroll', onScroll, {passive: true});
  addEventListener('resize', () => {
    requestMeasure();
    onScroll();
  }, {passive: true});
  addEventListener('hashchange', onScroll, {passive: true});
  reduced.addEventListener('change', requestMeasure);
  if ('ResizeObserver' in window) {
    const sizes = new ResizeObserver(requestMeasure);
    sizes.observe(rail);
    sizes.observe(viewport);
  }
  measure();
  updateSpy();

  // Space-bar easter egg in the final section.
  const space = $('#space-egg');
  const egg = $('#egg-stage');
  const eggLine = $('#egg-line');
  const final = $('.final');
  const lines = t.eggLines;
  let line = 0, timeout, press;

  function hideEgg() {
    clearTimeout(timeout);
    egg.classList.remove('on');
    egg.setAttribute('aria-hidden', 'true');
  }
  function showEgg() {
    eggLine.textContent = lines[line++ % lines.length];
    space.classList.add('pressed');
    clearTimeout(press);
    press = setTimeout(() => space.classList.remove('pressed'), 180);
    egg.classList.add('on');
    egg.setAttribute('aria-hidden', 'false');
    clearTimeout(timeout);
    timeout = setTimeout(hideEgg, 4500);
  }

  space.addEventListener('click', showEgg);
  egg.addEventListener('click', hideEgg);
  addEventListener('keydown', e => {
    if (e.key === 'Escape') {
      if (egg.classList.contains('on')) return hideEgg();
      if (hero.classList.contains('is-replaying')) return exitReplay();
      return;
    }
    if (e.code !== 'Space' || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    const active = document.activeElement;
    if (active && (active.matches('input, textarea, select, button, a, details, summary') || active.isContentEditable)) return;
    const rect = final.getBoundingClientRect();
    if (rect.top < innerHeight && rect.bottom > 80) {
      e.preventDefault();
      showEgg();
    }
  });
})();
