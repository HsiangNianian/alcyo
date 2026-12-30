(() => {
  const I18N = {
    en: {
      retryAudio: 'Retry audio', loadErr: 'Error',
      boxNames: ['Beta', 'Launch'], joiner: ' + ', starred: s => s + ' starred', drawAround: 'Draw around the text',
      pinned: 'Pinned to board', selected: 'Selected', pinCount: n => n + ' pinned',
      textOnly: 'Text only', zeroUploaded: '0 B uploaded',
      eggLines: ['★ Ship v1.0 this Friday', '□ Ana takes the launch post', 'Beta → Feedback → Launch'],
      voiceCue: 'You talk. It draws the meeting.',
      stackHint: 'Click card or press Space',
      stackCards: [
        { tag: '★ DECISION', main: 'Ship v1.0 this Friday', foot: '00:14 · On board' },
        { tag: '→ FLOW', main: 'Client → Gateway → Auth', foot: 'Auto-routed · Local' },
        { tag: '□ TASK', main: 'Ana takes the launch post', foot: 'Owner · Friday' },
        { tag: '● PRIVACY', main: '0 B audio leaves this room', foot: 'No account · No bot' },
      ],
    },
    'zh-CN': {
      retryAudio: '重试播放', loadErr: '加载失败',
      boxNames: ['内测', '发布'], joiner: '和', starred: s => s + '已标星', drawAround: '试着把文字圈在里面',
      pinned: '已钉到白板', selected: '已选中', pinCount: n => '已钉 ' + n + ' 张',
      textOnly: '仅发送文字', zeroUploaded: '上传 0 B',
      eggLines: ['★ 周五前发布 v1.0', '□ 林芳负责发布说明', '内测 → 反馈 → 正式发布'],
      voiceCue: '你只管说，板书它来画。',
      stackHint: '点击卡片或按空格翻阅',
      stackCards: [
        { tag: '★ 结论', main: '周五前发布 v1.0', foot: '00:14 · 已上板' },
        { tag: '→ 架构', main: '客户端 → 网关 → 鉴权', foot: '自动连线 · 本地' },
        { tag: '□ 待办', main: '林芳负责发布说明', foot: '负责人 · 周五' },
        { tag: '● 隐私', main: '录音 0 B 离开本机', foot: '无需账号 · 无机器人' },
      ],
    },
    'zh-TW': {
      retryAudio: '重試播放', loadErr: '載入失敗',
      boxNames: ['內測', '發布'], joiner: '和', starred: s => s + '已標星', drawAround: '試著把文字圈在裡面',
      pinned: '已釘到白板', selected: '已選取', pinCount: n => '已釘 ' + n + ' 張',
      textOnly: '僅傳送文字', zeroUploaded: '上傳 0 B',
      eggLines: ['★ 週五前發布 v1.0', '□ 林芳負責發布說明', '內測 → 回饋 → 正式發布'],
      voiceCue: '你只管說，板書它來畫。',
      stackHint: '點擊卡片或按空白鍵翻閱',
      stackCards: [
        { tag: '★ 結論', main: '週五前發布 v1.0', foot: '00:14 · 已上板' },
        { tag: '→ 架構', main: '用戶端 → 閘道 → 驗證', foot: '自動連線 · 本機' },
        { tag: '□ 待辦', main: '林芳負責發布說明', foot: '負責人 · 週五' },
        { tag: '● 隱私', main: '錄音 0 B 離開本機', foot: '免帳號 · 無機器人' },
      ],
    },
    es: {
      retryAudio: 'Reintentar audio', loadErr: 'Error',
      boxNames: ['Beta', 'Lanzamiento'], joiner: ' + ', starred: s => s + ' destacado', drawAround: 'Rodea el texto con un círculo',
      pinned: 'Fijado a la pizarra', selected: 'Seleccionado', pinCount: n => n + ' fijado',
      textOnly: 'Solo texto', zeroUploaded: '0 B subidos',
      eggLines: ['★ Publicar v1.0 este viernes', '□ Ana escribe la nota', 'Beta → Opiniones → Lanzamiento'],
      voiceCue: 'Tú hablas. Alcyo dibuja la reunión.',
      stackHint: 'Haz clic o pulsa Espacio',
      stackCards: [
        { tag: '★ DECISIÓN', main: 'Publicar v1.0 este viernes', foot: '00:14 · En pizarra' },
        { tag: '→ FLUJO', main: 'Cliente → Gateway → Auth', foot: 'Trazado local' },
        { tag: '□ TAREA', main: 'Ana escribe la nota', foot: 'Responsable · Viernes' },
        { tag: '● PRIVACIDAD', main: '0 B de audio salen de aquí', foot: 'Sin cuenta · Sin bot' },
      ],
    },
    ja: {
      retryAudio: '再生を再試行', loadErr: 'エラー',
      boxNames: ['ベータ', '公開'], joiner: 'と', starred: s => s + ' に星を付けました', drawAround: '文字を囲んでみてください',
      pinned: 'ボードに固定済み', selected: '選択中', pinCount: n => n + ' 件固定',
      textOnly: 'テキストのみ', zeroUploaded: '送信 0 B',
      eggLines: ['★ 今週金曜に v1.0 を公開', '□ 佐藤が告知記事を担当', 'ベータ → フィードバック → 公開'],
      voiceCue: '話すだけで、板書が生まれる。',
      stackHint: 'クリックまたはスペースでめくる',
      stackCards: [
        { tag: '★ 決定', main: '今週金曜に v1.0 を公開', foot: '00:14 · 板書済み' },
        { tag: '→ 構成', main: 'Client → Gateway → Auth', foot: '自動結線 · ローカル' },
        { tag: '□ タスク', main: '佐藤が告知記事を担当', foot: '担当 · 金曜' },
        { tag: '● プライバシー', main: '音声 0 B 送信', foot: 'アカウント不要 · ボット不要' },
      ],
    },
    ko: {
      retryAudio: '오디오 다시 시도', loadErr: '오류',
      boxNames: ['베타', '출시'], joiner: ' + ', starred: s => s + ' 별표됨', drawAround: '텍스트 주변을 둘러 그려 보세요',
      pinned: '보드에 고정됨', selected: '선택됨', pinCount: n => n + '개 고정',
      textOnly: '텍스트만 전송', zeroUploaded: '업로드 0 B',
      eggLines: ['★ 이번 주 금요일 v1.0 출시', '□ 민수가 출시 공지 작성', '베타 → 피드백 → 출시'],
      voiceCue: '말하면, 회의록이 그려집니다.',
      stackHint: '클릭하거나 스페이스 키를 누르세요',
      stackCards: [
        { tag: '★ 결정', main: '이번 주 금요일 v1.0 출시', foot: '00:14 · 보드에 표시' },
        { tag: '→ 흐름', main: 'Client → Gateway → Auth', foot: '자동 연결 · 로컬' },
        { tag: '□ 할 일', main: '민수가 출시 공지 작성', foot: '담당 · 금요일' },
        { tag: '● 프라이버시', main: '오디오 0 B 외부 전송', foot: '계정 없음 · 봇 없음' },
      ],
    },
    fr: {
      retryAudio: 'Réessayer l’audio', loadErr: 'Erreur',
      boxNames: ['Bêta', 'Lancement'], joiner: ' + ', starred: s => s + ' marqué', drawAround: 'Entourez le texte',
      pinned: 'Épinglé au tableau', selected: 'Sélectionné', pinCount: n => n + ' épinglé',
      textOnly: 'Texte seul', zeroUploaded: '0 B envoyé',
      eggLines: ['★ Sortie v1.0 ce vendredi', '□ Ana rédige l’annonce', 'Bêta → Retours → Lancement'],
      voiceCue: 'Vous parlez. Il dessine la réunion.',
      stackHint: 'Cliquez ou appuyez sur Espace',
      stackCards: [
        { tag: '★ DÉCISION', main: 'Sortie v1.0 ce vendredi', foot: '00:14 · Sur le tableau' },
        { tag: '→ FLUX', main: 'Client → Gateway → Auth', foot: 'Tracé local' },
        { tag: '□ TÂCHE', main: 'Ana rédige l’annonce', foot: 'Responsable · Vendredi' },
        { tag: '● VIE PRIVÉE', main: '0 B audio quitte la salle', foot: 'Sans compte · Sans bot' },
      ],
    },
    de: {
      retryAudio: 'Audio erneut testen', loadErr: 'Fehler',
      boxNames: ['Beta', 'Launch'], joiner: ' + ', starred: s => s + ' markiert', drawAround: 'Text einkreisen',
      pinned: 'Auf Tafel gepinnt', selected: 'Ausgewählt', pinCount: n => n + ' gepinnt',
      textOnly: 'Nur Text', zeroUploaded: '0 B hochgeladen',
      eggLines: ['★ v1.0 diesen Freitag', '□ Ana schreibt den Beitrag', 'Beta → Feedback → Launch'],
      voiceCue: 'Du sprichst. Es zeichnet mit.',
      stackHint: 'Klicken oder Leertaste drücken',
      stackCards: [
        { tag: '★ ENTSCHEID', main: 'v1.0 diesen Freitag', foot: '00:14 · Auf dem Board' },
        { tag: '→ ABLAUF', main: 'Client → Gateway → Auth', foot: 'Lokal verbunden' },
        { tag: '□ AUFGABE', main: 'Ana schreibt den Beitrag', foot: 'Offen · Freitag' },
        { tag: '● PRIVAT', main: '0 B Audio verlässt das Gerät', foot: 'Ohne Konto · Kein Bot' },
      ],
    },
    pt: {
      retryAudio: 'Tentar áudio novamente', loadErr: 'Erro',
      boxNames: ['Beta', 'Lançamento'], joiner: ' + ', starred: s => s + ' marcado', drawAround: 'Contorne o texto',
      pinned: 'Fixado no quadro', selected: 'Selecionado', pinCount: n => n + ' fixado',
      textOnly: 'Apenas texto', zeroUploaded: '0 B enviados',
      eggLines: ['★ Lançar v1.0 sexta-feira', '□ Ana cuida do anúncio', 'Beta → Feedback → Lançamento'],
      voiceCue: 'Você fala. Ele desenha a reunião.',
      stackHint: 'Clique ou pressione Espaço',
      stackCards: [
        { tag: '★ DECISÃO', main: 'Lançar v1.0 sexta-feira', foot: '00:14 · No quadro' },
        { tag: '→ FLUXO', main: 'Client → Gateway → Auth', foot: 'Traçado local' },
        { tag: '□ TAREFA', main: 'Ana cuida do anúncio', foot: 'Responsável · Sexta' },
        { tag: '● PRIVACIDADE', main: '0 B de áudio saem daqui', foot: 'Sem conta · Sem bot' },
      ],
    },
    it: {
      retryAudio: 'Riprova audio', loadErr: 'Errore',
      boxNames: ['Beta', 'Lancio'], joiner: ' + ', starred: s => s + ' evidenziato', drawAround: 'Cerchia il testo',
      pinned: 'Fissato alla lavagna', selected: 'Selezionato', pinCount: n => n + ' fissato',
      textOnly: 'Solo testo', zeroUploaded: '0 B inviati',
      eggLines: ['★ Rilascio v1.0 venerdì', '□ Ana scrive il post', 'Beta → Feedback → Lancio'],
      voiceCue: 'Parli tu. Lui disegna la riunione.',
      stackHint: 'Clicca o premi Spazio',
      stackCards: [
        { tag: '★ DECISIONE', main: 'Rilascio v1.0 venerdì', foot: '00:14 · Sulla lavagna' },
        { tag: '→ FLUSSO', main: 'Client → Gateway → Auth', foot: 'Tracciato locale' },
        { tag: '□ ATTIVITÀ', main: 'Ana scrive il post', foot: 'Responsabile · Venerdì' },
        { tag: '● PRIVACY', main: '0 B audio esce dal device', foot: 'Nessun account · Zero bot' },
      ],
    },
    ru: {
      retryAudio: 'Повторить аудио', loadErr: 'Ошибка',
      boxNames: ['Бета', 'Релиз'], joiner: ' + ', starred: s => s + ' отмечено', drawAround: 'Обведите текст',
      pinned: 'Закреплено на доске', selected: 'Выбрано', pinCount: n => 'Закреплено: ' + n,
      textOnly: 'Только текст', zeroUploaded: 'Загружено 0 B',
      eggLines: ['★ Выпустить v1.0 в пятницу', '□ Анна пишет анонс', 'Бета → Отзывы → Релиз'],
      voiceCue: 'Вы говорите. Он рисует встречу.',
      stackHint: 'Нажмите или пробел',
      stackCards: [
        { tag: '★ РЕШЕНИЕ', main: 'Выпустить v1.0 в пятницу', foot: '00:14 · На доске' },
        { tag: '→ СХЕМА', main: 'Client → Gateway → Auth', foot: 'Локально' },
        { tag: '□ ЗАДАЧА', main: 'Анна пишет анонс', foot: 'Срок · Пятница' },
        { tag: '● ПРИВАТНОСТЬ', main: '0 B аудио уходит в сеть', foot: 'Без аккаунта · Без бота' },
      ],
    },
  };
  const t = I18N[document.documentElement.lang] || I18N.en;
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const still = document.documentElement.classList.contains('still');
  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => root.querySelectorAll(sel);
  const instantOrSmooth = () => (reduced.matches ? 'instant' : 'smooth');

  // Signature Alcyo "Speech → Whiteboard Ink" hero entrance (top-to-bottom, left-to-right; draw before appear).
  (function runWhiteboardDraft() {
    const html = document.documentElement;
    const emitHeroDone = () => {
      if (window.__alcyoHeroDone) return;
      window.__alcyoHeroDone = true;
      dispatchEvent(new Event('alcyo:hero-done'));
    };
    if (still || reduced.matches || !html.classList.contains('ad-draft')) {
      html.classList.add('ad-done');
      html.classList.remove('ad-draft');
      emitHeroDone();
      return;
    }
    const hero = $('.hero');
    if (!hero) {
      html.classList.add('ad-done');
      html.classList.remove('ad-draft');
      emitHeroDone();
      return;
    }
    let started = false, cleaned = false;
    const timers = [];
    const after = (fn, ms) => {
      const id = setTimeout(fn, ms);
      timers.push(id);
      return id;
    };
    const isHashOutsideHero = (rawHash) => {
      if (!rawHash || rawHash.length < 2) return false;
      let id = rawHash.slice(1);
      try { id = decodeURIComponent(id); } catch {}
      const el = document.getElementById(id);
      return Boolean(el && !hero.contains(el));
    };
    const onHeroJump = (e) => {
      if (cleaned) return;
      const hash = (e && e.detail && e.detail.hash) || location.hash;
      if (isHashOutsideHero(hash)) {
        clearTimeout(failsafe);
        cleanup();
      }
    };
    const cleanup = () => {
      if (cleaned) return;
      cleaned = true;
      timers.forEach(clearTimeout);
      timers.length = 0;
      removeEventListener('hashchange', onHeroJump);
      removeEventListener('alcyo:hash-jump', onHeroJump);
      hero.querySelectorAll('.ad-stage').forEach(el => el.remove());
      hero.querySelectorAll('.ad-inked').forEach(el => el.classList.remove('ad-inked'));
      html.classList.add('ad-done');
      html.classList.remove('ad-draft');
      emitHeroDone();
    };
    const failsafe = setTimeout(cleanup, 3000);
    addEventListener('hashchange', onHeroJump);
    addEventListener('alcyo:hash-jump', onHeroJump);
    if (isHashOutsideHero(location.hash)) {
      clearTimeout(failsafe);
      cleanup();
      return;
    }

    const start = () => {
      if (started || cleaned) return;
      started = true;
      const hr = hero.getBoundingClientRect();
      if (isHashOutsideHero(location.hash) || hr.bottom < Math.min(140, innerHeight * 0.25)) {
        clearTimeout(failsafe);
        cleanup();
        return;
      }
      const W = Math.round(hr.width);
      const H = Math.round(hr.height);
      const rel = (el, baseRect = hr) => {
        if (!el) return null;
        const r = el.getBoundingClientRect();
        if (r.width < 10 || r.height < 10) return null;
        return { el, x: r.left - baseRect.left, y: r.top - baseRect.top, w: r.width, h: r.height };
      };
      const h1 = rel(hero.querySelector('h1.display'));
      const verPill = rel(hero.querySelector('.ver-pill'));
      const sub = rel(hero.querySelector('.sub'));
      const checks = rel(hero.querySelector('.checks'));
      const fine = rel(hero.querySelector('.hero-fine'));
      const specLinks = Array.from(hero.querySelectorAll('.spec-strip > a'));
      const live = rel(hero.querySelector('.hero-live'));
      if (!h1 || !live) {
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
      const r1 = n => Math.round(n * 10) / 10;
      const svg = mkSvg('svg', { class: 'ad-canvas', viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: 'none' });
      const addPath = (cls, d, delayMs = 0) => {
        const p = mkSvg('path', { class: `ad-ink ${cls}`, pathLength: '100', d });
        if (delayMs) p.style.setProperty('--ad-d', delayMs + 'ms');
        svg.append(p);
        return p;
      };

      // Continuous clockwise hand-drawn rounded box starting near top-left.
      const cwBoxD = (x, y, w, h, rad = 14) => {
        const r = Math.min(rad, w / 2, h / 2);
        const ov = Math.min(10, Math.max(4, w * 0.04));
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
      // Continuous clockwise capsule/pill outline.
      const cwPillD = (x, y, w, h) => cwBoxD(x, y, w, h, h / 2);
      // Continuous clockwise vermilion lasso loop with overlapping top-left tail.
      const cwLassoD = (x, y, w, h) => {
        const lx = x - 8, ly = y - 6, lw = w + 16, lh = h + 12;
        const lcx = lx + lw / 2, lcy = ly + lh / 2, rx = lw / 2 + 1;
        return `M${r1(lx + 10)} ${r1(ly + 1.5)} `
          + `C${r1(lcx)} ${r1(ly - 4.5)}, ${r1(lx + lw + 3)} ${r1(ly - 2)}, ${r1(lx + lw + 2)} ${r1(lcy - 1)} `
          + `C${r1(lx + lw + 4)} ${r1(ly + lh + 3)}, ${r1(lx + 14)} ${r1(ly + lh + 5)}, ${r1(lx + 2)} ${r1(lcy + 2)} `
          + `C${r1(lx - 4)} ${r1(ly + 2)}, ${r1(lx + 4)} ${r1(ly - 2)}, ${r1(lx + 26)} ${r1(ly - 1)}`;
      };
      const ruleD = (x1, y, x2, bow = -1.6) =>
        `M${r1(x1)} ${r1(y + 0.8)} Q${r1((x1 + x2) / 2)} ${r1(y + bow)} ${r1(x2)} ${r1(y - 0.5)}`;

      // 1) Version pill (clockwise capsule)
      const verPath = verPill ? addPath('ad-ink--pill', cwPillD(verPill.x - 4, verPill.y - 4, verPill.w + 8, verPill.h + 8)) : null;

      // 2) Headline highlighter + two separate left-to-right vermilion underlines
      const em = h1.el.querySelector('em');
      let hlD = '';
      if (em) {
        const rects = Array.from(em.getClientRects()).filter(r => r.width > 12 && r.height > 10);
        hlD = rects.map(r => {
          const x1 = r.left - hr.left - 4;
          const x2 = r.right - hr.left + 6;
          const y = r.top - hr.top + r.height * 0.68;
          return ruleD(x1, y, x2, -2.2);
        }).join(' ');
      }
      if (!hlD) {
        hlD = ruleD(h1.x - 4, h1.y + h1.h * 0.78, h1.x + Math.min(h1.w * 0.72, 340), -2.5);
      }
      const hlPath = addPath('ad-ink--hl', hlD);
      const ux1 = h1.x - 3, ux2 = h1.x + Math.min(h1.w * 0.94, 460), uy = h1.y + h1.h + 4;
      const ulPath1 = addPath('ad-ink--red', ruleD(ux1, uy, ux2, -4.2));
      const ulPath2 = addPath('ad-ink--red', ruleD(ux1 + 10, uy + 5.8, ux2 - 14, -2.6), 150);

      // 3) Checks + hero-fine subtle rules
      const checksPath = checks ? addPath('ad-ink--pill', ruleD(checks.x, checks.y + checks.h + 2, checks.x + Math.min(checks.w, 380), -1.4)) : null;
      const finePath = fine ? addPath('ad-ink--pill', ruleD(fine.x, fine.y + fine.h + 2, fine.x + Math.min(fine.w, 420), -1.3)) : null;

      // 4) Spec cards (clockwise rounded boxes)
      const specEntries = specLinks.map(el => {
        const b = rel(el);
        if (!b) return null;
        return { el, path: addPath('ad-ink--charcoal', cwBoxD(b.x - 4, b.y - 4, b.w + 8, b.h + 8, 15)) };
      }).filter(Boolean);

      // 5) Curved charcoal connector arrow + arrowhead (delayed until shaft reaches target)
      let arrowPath = null, arrowHeadPath = null;
      let anchorRight = h1.x + h1.w, anchorY = h1.y + h1.h * 0.56;
      if (em) {
        const er = Array.from(em.getClientRects()).filter(r => r.width > 12 && r.height > 10);
        if (er.length) {
          const lastEr = er[er.length - 1];
          anchorRight = lastEr.right - hr.left;
          anchorY = lastEr.top - hr.top + lastEr.height * 0.52;
        }
      }
      if (W >= 1001 && live.x - anchorRight >= 48) {
        const sx = anchorRight + 18;
        const sy = anchorY - 4;
        const ex = live.x - 12;
        const ey = Math.max(live.y + 44, Math.min(live.y + live.h * 0.36, sy - 6));
        const span = ex - sx;
        const c1x = sx + span * 0.42, c1y = sy - 22;
        const c2x = ex - span * 0.28, c2y = ey - 10;
        arrowPath = addPath('ad-ink--charcoal', `M${r1(sx)} ${r1(sy)} C${r1(c1x)} ${r1(c1y)}, ${r1(c2x)} ${r1(c2y)}, ${r1(ex)} ${r1(ey)}`);
        const ang = Math.atan2(ey - c2y, ex - c2x);
        const al = 10;
        arrowHeadPath = addPath('ad-ink--charcoal',
          `M${r1(ex - al * Math.cos(ang - 0.52))} ${r1(ey - al * Math.sin(ang - 0.52))} L${r1(ex)} ${r1(ey)} L${r1(ex - al * Math.cos(ang + 0.52))} ${r1(ey - al * Math.sin(ang + 0.52))}`, 240);
      }

      // 6) Continuous clockwise rounded marker frame around .hero-live
      const boardPath = addPath('ad-ink--charcoal', cwBoxD(live.x - 7, live.y - 7, live.w + 14, live.h + 14, 24));

      // 7) Single-stroke hand-drawn 5-point vermilion star outside .hero-live top-right corner
      const scx = live.x + live.w - 4, scy = live.y - 6, sr = 12.5, rot = -0.18;
      const starPts = [0, 2, 4, 1, 3, 0].map(idx => {
        const a = rot - Math.PI / 2 + (idx * 2 * Math.PI) / 5;
        return [r1(scx + Math.cos(a) * sr), r1(scy + Math.sin(a) * sr)];
      });
      const starD = `M${starPts[0][0]} ${starPts[0][1]} ` + starPts.slice(1).map(p => `L${p[0]} ${p[1]}`).join(' ');
      const starPath = addPath('ad-ink--star', starD);

      stage.append(svg);

      // Live mic whisper pill floating cleanly above the trust strip.
      const voice = document.createElement('div');
      voice.className = 'ad-voice';
      const trust = hero.querySelector('.hero-trust');
      if (trust) {
        const tr = trust.getBoundingClientRect();
        if (tr.height > 0 && tr.top < hr.bottom) {
          voice.style.bottom = Math.round(hr.bottom - tr.top + 14) + 'px';
        }
      }
      const vdot = document.createElement('i');
      vdot.className = 'ad-vdot';
      const vwave = document.createElement('span');
      vwave.className = 'ad-vwave';
      for (let i = 0; i < 4; i++) vwave.append(document.createElement('i'));
      const vtxt = document.createElement('span');
      vtxt.className = 'ad-vtxt';
      vtxt.textContent = t.voiceCue || 'You talk. It draws the meeting.';
      voice.append(vdot, vwave, vtxt);
      stage.append(voice);

      hero.append(stage);
      // Force initial layout flush so stroke-dashoffset: 106 -> 0 animates smoothly clockwise.
      void svg.getBoundingClientRect();

      const fadePaths = (paths, atMs) => {
        const list = paths.filter(Boolean);
        if (!list.length) return;
        after(() => list.forEach(p => p.classList.add('is-gone')), atMs);
      };

      const drawBtnOutlines = () => {
        const curHr = hero.getBoundingClientRect();
        const btns = Array.from(hero.querySelectorAll('#get-hero > a'));
        btns.forEach((el, i) => {
          const b = rel(el);
          if (!b) return;
          const x = b.x + (hr.left - curHr.left);
          const y = b.y + (hr.top - curHr.top);
          const p = i === 0
            ? addPath('ad-ink--loop', cwLassoD(x, y, b.w, b.h))
            : addPath('ad-ink--pill', cwPillD(x - 4, y - 4, b.w + 8, b.h + 8));
          void p.getBoundingClientRect();
          after(() => p.classList.add('is-drawn'), i * 100);
          after(() => el.classList.add('ad-inked'), 260 + i * 80);
          fadePaths([p], 620 + i * 80);
        });
      };

      // Strict top-to-bottom, left-to-right clockwise choreography — EVERY component covered:
      after(() => {
        voice.classList.add('is-on');
        verPath?.classList.add('is-drawn');
      }, 20);
      after(() => {
        verPill?.el.classList.add('ad-inked');
      }, 210);
      fadePaths([verPath], 550);
      after(() => {
        hlPath.classList.add('is-drawn');
        ulPath1.classList.add('is-drawn');
        ulPath2.classList.add('is-drawn');
      }, 130);
      after(() => {
        h1.el.classList.add('ad-inked');
        sub?.el.classList.add('ad-inked');
      }, 360);
      fadePaths([hlPath, ulPath1, ulPath2], 760);
      after(() => {
        checksPath?.classList.add('is-drawn');
      }, 310);
      after(() => {
        checks?.el.classList.add('ad-inked');
      }, 480);
      fadePaths([checksPath], 820);
      after(drawBtnOutlines, 420);
      after(() => {
        finePath?.classList.add('is-drawn');
      }, 620);
      after(() => {
        fine?.el.classList.add('ad-inked');
      }, 790);
      fadePaths([finePath], 1120);
      specEntries.forEach((entry, i) => {
        after(() => entry.path.classList.add('is-drawn'), 680 + i * 110);
        after(() => entry.el.classList.add('ad-inked'), 920 + i * 110);
        fadePaths([entry.path], 1260 + i * 110);
      });
      after(() => {
        arrowPath?.classList.add('is-drawn');
        arrowHeadPath?.classList.add('is-drawn');
        boardPath.classList.add('is-drawn');
      }, 820);
      after(() => {
        live.el.classList.add('ad-inked');
        starPath.classList.add('is-drawn');
      }, 1240);
      fadePaths([arrowPath, arrowHeadPath, boardPath, starPath], 1660);
      after(() => {
        // Belt-and-suspenders sweep so no hero child can ever stay hidden.
        hero.querySelectorAll('.ver-pill, h1.display, .sub, .checks, #get-hero > a, .hero-fine, .spec-strip > a, .hero-live').forEach(el => el.classList.add('ad-inked'));
        stage.classList.add('is-out');
        voice.classList.remove('is-on');
        stage.addEventListener('transitionend', e => {
          if (e.target === stage) {
            clearTimeout(failsafe);
            cleanup();
          }
        });
        after(() => { clearTimeout(failsafe); cleanup(); }, 480);
      }, 1720);
    };

    if (window.__alcyoLoaderDone) {
      requestAnimationFrame(start);
    } else {
      addEventListener('alcyo:loader-done', () => requestAnimationFrame(start), { once: true });
      after(start, 950);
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

  // Final CTA tactile stacked paper cards (andlabdesign.com-inspired) + Space key shortcut.
  const space = $('#space-egg');
  const egg = $('#egg-stage');
  const eggLine = $('#egg-line');
  const final = $('.final');
  const frame = $('.final .frame');
  const lines = t.eggLines;
  const stackData = t.stackCards || [
    { tag: '★ DECISION', main: 'Ship v1.0 this Friday', foot: '00:14 · On board' },
    { tag: '→ FLOW', main: 'Client → Gateway → Auth', foot: 'Auto-routed · Local' },
    { tag: '□ TASK', main: 'Ana takes the launch post', foot: 'Owner · Friday' },
    { tag: '● PRIVACY', main: '0 B audio leaves this room', foot: 'No account · No bot' },
  ];
  let line = 0, timeout, press, cycling = false;
  let stackEl = null, stackOrder = [], stackNodes = [];

  if (frame) {
    frame.classList.add('has-stack');
    stackEl = document.createElement('div');
    stackEl.className = 'fr-stack';
    stackEl.setAttribute('role', 'button');
    stackEl.setAttribute('tabindex', '0');
    stackEl.setAttribute('aria-label', t.stackHint || 'Click card or press Space');

    stackNodes = stackData.map((data, i) => {
      const card = document.createElement('article');
      card.className = 'fr-card';
      card.dataset.pos = String(i);
      card.dataset.cardIdx = String(i);

      const top = document.createElement('div');
      top.className = 'frc-top';
      const mark = document.createElement('span');
      mark.className = 'frc-mark';
      mark.textContent = data.tag;
      const num = document.createElement('span');
      num.textContent = `0${i + 1} / 0${stackData.length}`;
      top.append(mark, num);

      const main = document.createElement('p');
      main.className = 'frc-main';
      main.textContent = data.main;

      const sub = document.createElement('div');
      sub.className = 'frc-sub';
      sub.textContent = data.foot;

      card.append(top, main, sub);
      stackEl.append(card);
      return card;
    });
    stackOrder = stackNodes.slice();

    const hint = document.createElement('span');
    hint.className = 'fr-hint';
    hint.textContent = t.stackHint || 'Click card or press Space';
    stackEl.append(hint);

    frame.append(stackEl);

    if (!still && !reduced.matches) {
      frame.addEventListener('pointermove', e => {
        if (e.pointerType === 'touch') return;
        const r = frame.getBoundingClientRect();
        const nx = (e.clientX - r.left) / Math.max(1, r.width) - 0.5;
        const ny = (e.clientY - r.top) / Math.max(1, r.height) - 0.5;
        stackEl.style.setProperty('--px', (nx * 14).toFixed(1) + 'px');
        stackEl.style.setProperty('--py', (ny * 12).toFixed(1) + 'px');
      }, { passive: true });
      frame.addEventListener('pointerleave', () => {
        stackEl.style.setProperty('--px', '0px');
        stackEl.style.setProperty('--py', '0px');
      });
    }
  }

  function applyOrder() {
    stackOrder.forEach((node, pos) => {
      node.dataset.pos = String(pos);
      node.classList.remove('is-tuck');
    });
  }

  function cycleCard() {
    space.classList.add('pressed');
    clearTimeout(press);
    press = setTimeout(() => space.classList.remove('pressed'), 180);

    if (!stackOrder.length) {
      eggLine.textContent = lines[line++ % lines.length];
      egg.classList.add('on');
      egg.setAttribute('aria-hidden', 'false');
      clearTimeout(timeout);
      timeout = setTimeout(hideEgg, 4500);
      return;
    }
    if (cycling) return;
    const front = stackOrder[0];
    const rotate = () => {
      stackOrder.push(stackOrder.shift());
      applyOrder();
      const idx = Number(stackOrder[0].dataset.cardIdx || 0);
      if (eggLine && stackData[idx]) eggLine.textContent = stackData[idx].main;
      cycling = false;
    };
    if (still || reduced.matches) {
      rotate();
      return;
    }
    cycling = true;
    front.classList.add('is-tuck');
    setTimeout(rotate, 200);
  }

  function hideEgg() {
    clearTimeout(timeout);
    egg.classList.remove('on');
    egg.setAttribute('aria-hidden', 'true');
  }
  function showEgg() {
    cycleCard();
  }

  if (stackEl) {
    stackEl.addEventListener('pointerdown', e => {
      if (e.pointerType !== 'touch') e.preventDefault();
    });
    stackEl.addEventListener('click', cycleCard);
    stackEl.addEventListener('keydown', e => {
      if (e.key === 'Enter' || e.code === 'Space') {
        e.preventDefault();
        cycleCard();
      }
    });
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
    if (active && (active.matches('input, textarea, select, button, a, details, summary, [role="button"]') || active.isContentEditable)) return;
    const rect = final.getBoundingClientRect();
    if (rect.top < innerHeight && rect.bottom > 80) {
      e.preventDefault();
      showEgg();
    }
  });
})();
