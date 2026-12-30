//! Trunk bundles the assets first; this renders the pages into its staging directory before publication.
//! The download sizes are read from the latest release, so the page always shows what is really there.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const LATEST: &str = "https://api.github.com/repos/HsiangNianian/alcyo/releases/latest";

/// The latest release's packages, as file name and size in bytes.
type Assets = Vec<(String, u64)>;

fn parse_assets(release: &serde_json::Value) -> Assets {
    release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["name"].as_str()?.to_owned(), a["size"].as_u64()?)))
        .collect()
}

/// `trunk serve` runs this on every change, so a fetched release is kept for an hour.
fn cache_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/site-release.json")
}

fn fetch_release() -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let mut request = ureq::get(LATEST)
        .timeout(Duration::from_secs(10))
        .set("Accept", "application/vnd.github+json");
    // CI passes its token, so the API's limit for anonymous callers never fails a build.
    if let Ok(token) = env::var("GITHUB_TOKEN") {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    Ok(request.call()?.into_json()?)
}

/// The latest release's packages: fresh from the cache, else fetched. Offline, the page goes without sizes,
/// unless `ALCYO_REQUIRE_RELEASE` is set, as it is for the published site.
fn release_assets() -> Result<Assets, Box<dyn std::error::Error>> {
    let cache = cache_path();
    let fresh = fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < Duration::from_secs(3600));
    if fresh {
        if let Ok(release) = fs::read_to_string(&cache)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))
        {
            return Ok(parse_assets(&release));
        }
    }
    match fetch_release() {
        Ok(release) => {
            let _ = fs::write(&cache, release.to_string());
            let assets = parse_assets(&release);
            if assets.is_empty() && env::var_os("ALCYO_REQUIRE_RELEASE").is_some() {
                return Err("the latest release lists no packages".into());
            }
            Ok(assets)
        }
        Err(e) if env::var_os("ALCYO_REQUIRE_RELEASE").is_some() => Err(format!("reading the latest release: {e}").into()),
        Err(e) => {
            eprintln!("alcyo-site-gen: no download sizes, the latest release could not be read: {e}");
            Ok(Assets::new())
        }
    }
}

/// The size of a package, named as the page names it: `linux`, `macos-en`, and so on. Packages for
/// different processors of one system differ by a few megabytes, so the larger is shown.
fn package_size(assets: &Assets, key: &str) -> Option<u64> {
    let (system, variant) = key.split_once('-').map_or((key, ""), |(s, v)| (s, v));
    // The Mac is offered as a disk image since 0.34.0; a release from before has only the zip.
    let exts: &[&str] = match system {
        "linux" => &["tar.gz"],
        "macos" => &["dmg", "zip"],
        _ => &["zip"],
    };
    let variant = if variant.is_empty() { String::new() } else { format!("-{variant}") };
    exts.iter().find_map(|ext| {
        let ending = format!("-{system}{variant}.{ext}");
        assets.iter().filter(|(name, _)| name.starts_with("alcyo-") && name.ends_with(&ending)).map(|&(_, size)| size).max()
    })
}

fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{} MB", mb.round().max(1.0))
    }
}

/// Fills each `{{ size:<package> }}` with the package's size, or leaves it empty when it is not known.
fn fill_sizes(content: &str, assets: &Assets) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("{{ size:") {
        out.push_str(&rest[..start]);
        let Some(len) = rest[start..].find(" }}") else { break };
        let key = &rest[start + 8..start + len];
        out.push_str(&package_size(assets, key).map(human_size).unwrap_or_default());
        rest = &rest[start + len + 3..];
    }
    out.push_str(rest);
    out
}

/// The languages the site is written in. English lives at the root; every other language lives under its slug.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    En,
    Zh,
    ZhTw,
    Es,
    Ja,
    Ko,
    Fr,
    De,
    Pt,
    It,
    Ru,
}

impl Lang {
    const ALL: [Lang; 11] = [
        Lang::En,
        Lang::Zh,
        Lang::ZhTw,
        Lang::Es,
        Lang::Ja,
        Lang::Ko,
        Lang::Fr,
        Lang::De,
        Lang::Pt,
        Lang::It,
        Lang::Ru,
    ];

    /// The folder prefix for this language's pages (`""` for English at the root).
    fn slug(self) -> &'static str {
        match self {
            Lang::En => "",
            Lang::Zh => "zh",
            Lang::ZhTw => "zh-tw",
            Lang::Es => "es",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::Pt => "pt",
            Lang::It => "it",
            Lang::Ru => "ru",
        }
    }

    /// The page's `lang`, and its `hreflang` where another page names it.
    fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh-CN",
            Lang::ZhTw => "zh-TW",
            Lang::Es => "es",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::Pt => "pt",
            Lang::It => "it",
            Lang::Ru => "ru",
        }
    }

    fn og_locale(self) -> &'static str {
        match self {
            Lang::En => "en_US",
            Lang::Zh => "zh_CN",
            Lang::ZhTw => "zh_TW",
            Lang::Es => "es_ES",
            Lang::Ja => "ja_JP",
            Lang::Ko => "ko_KR",
            Lang::Fr => "fr_FR",
            Lang::De => "de_DE",
            Lang::Pt => "pt_PT",
            Lang::It => "it_IT",
            Lang::Ru => "ru_RU",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Zh => "简体中文",
            Lang::ZhTw => "繁體中文",
            Lang::Es => "Español",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::Pt => "Português",
            Lang::It => "Italiano",
            Lang::Ru => "Русский",
        }
    }

    fn aria_label(self) -> &'static str {
        match self {
            Lang::En => "Language",
            Lang::Zh => "语言",
            Lang::ZhTw => "語言",
            Lang::Es => "Idioma",
            Lang::Ja => "言語",
            Lang::Ko => "언어",
            Lang::Fr => "Langue",
            Lang::De => "Sprache",
            Lang::Pt => "Idioma",
            Lang::It => "Lingua",
            Lang::Ru => "Язык",
        }
    }

    fn flag_svg(self) -> &'static str {
        match self {
            Lang::En => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#fff"/><path d="M0 0h20v1.8H0zm0 3.5h20v1.8H0zm0 3.5h20v1.8H0zm0 3.5h20v1.8H0z" fill="#b22234"/><rect width="9" height="7.4" fill="#3c3b6e"/><circle cx="2.2" cy="2.1" r=".6" fill="#fff"/><circle cx="4.5" cy="2.1" r=".6" fill="#fff"/><circle cx="6.8" cy="2.1" r=".6" fill="#fff"/><circle cx="3.3" cy="3.8" r=".6" fill="#fff"/><circle cx="5.7" cy="3.8" r=".6" fill="#fff"/><circle cx="2.2" cy="5.4" r=".6" fill="#fff"/><circle cx="4.5" cy="5.4" r=".6" fill="#fff"/><circle cx="6.8" cy="5.4" r=".6" fill="#fff"/></svg>"##,
            Lang::Zh | Lang::ZhTw => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#de2910"/><polygon points="4.2,2.2 4.8,4 6.7,4 5.2,5.1 5.7,6.9 4.2,5.8 2.7,6.9 3.2,5.1 1.7,4 3.6,4" fill="#ffde00"/><circle cx="8" cy="2.3" r=".55" fill="#ffde00"/><circle cx="9.2" cy="3.9" r=".55" fill="#ffde00"/><circle cx="9.1" cy="5.9" r=".55" fill="#ffde00"/><circle cx="7.9" cy="7.2" r=".55" fill="#ffde00"/></svg>"##,
            Lang::Es => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#aa151b"/><rect y="3.5" width="20" height="7" fill="#f1bf00"/></svg>"##,
            Lang::Ja => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#fff"/><circle cx="10" cy="7" r="3.7" fill="#bc002d"/></svg>"##,
            Lang::Ko => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#fff"/><path d="M10 3.7a3.3 3.3 0 0 1 0 6.6 1.65 1.65 0 0 1 0-3.3 1.65 1.65 0 0 0 0-3.3z" fill="#cd2e3a"/><path d="M10 10.3a3.3 3.3 0 0 1 0-6.6 1.65 1.65 0 0 1 0 3.3 1.65 1.65 0 0 0 0 3.3z" fill="#0047a0"/><path d="M3.4 4.2l1.6-1.4M4.1 5l1.6-1.4M15 2.8l1.6 1.4M14.3 3.6l1.6 1.4M3.4 9.8l1.6 1.4M4.1 9l1.6 1.4M15 11.2l1.6-1.4M14.3 10.4l1.6-1.4" stroke="#141210" stroke-width=".9" stroke-linecap="round"/></svg>"##,
            Lang::Fr => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#fff"/><rect width="6.7" height="14" fill="#002395"/><rect x="13.3" width="6.7" height="14" fill="#ed2939"/></svg>"##,
            Lang::De => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#dd0000"/><rect width="20" height="4.7" fill="#141210"/><rect y="9.3" width="20" height="4.7" fill="#ffce00"/></svg>"##,
            Lang::Pt => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#ff0000"/><rect width="8" height="14" fill="#006600"/><circle cx="8" cy="7" r="2.2" fill="#ffcc00"/></svg>"##,
            Lang::It => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#fff"/><rect width="6.7" height="14" fill="#009246"/><rect x="13.3" width="6.7" height="14" fill="#ce2b37"/></svg>"##,
            Lang::Ru => r##"<svg class="lang-flag" viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" rx="2" fill="#0039a6"/><rect width="20" height="4.7" fill="#fff"/><rect y="9.3" width="20" height="4.7" fill="#d52b1e"/></svg>"##,
        }
    }

    fn nav_html(self) -> &'static str {
        match self {
            Lang::En => include_str!("../pages/nav.html"),
            Lang::Zh => include_str!("../pages/zh/nav.html"),
            Lang::ZhTw => include_str!("../pages/zh-tw/nav.html"),
            Lang::Es => include_str!("../pages/es/nav.html"),
            Lang::Ja => include_str!("../pages/ja/nav.html"),
            Lang::Ko => include_str!("../pages/ko/nav.html"),
            Lang::Fr => include_str!("../pages/fr/nav.html"),
            Lang::De => include_str!("../pages/de/nav.html"),
            Lang::Pt => include_str!("../pages/pt/nav.html"),
            Lang::It => include_str!("../pages/it/nav.html"),
            Lang::Ru => include_str!("../pages/ru/nav.html"),
        }
    }

    fn footer_html(self) -> &'static str {
        match self {
            Lang::En => include_str!("../pages/footer.html"),
            Lang::Zh => include_str!("../pages/zh/footer.html"),
            Lang::ZhTw => include_str!("../pages/zh-tw/footer.html"),
            Lang::Es => include_str!("../pages/es/footer.html"),
            Lang::Ja => include_str!("../pages/ja/footer.html"),
            Lang::Ko => include_str!("../pages/ko/footer.html"),
            Lang::Fr => include_str!("../pages/fr/footer.html"),
            Lang::De => include_str!("../pages/de/footer.html"),
            Lang::Pt => include_str!("../pages/pt/footer.html"),
            Lang::It => include_str!("../pages/it/footer.html"),
            Lang::Ru => include_str!("../pages/ru/footer.html"),
        }
    }

    fn not_found_html(self) -> &'static str {
        match self {
            Lang::En => include_str!("../pages/404.html"),
            Lang::Zh => include_str!("../pages/zh/404.html"),
            Lang::ZhTw => include_str!("../pages/zh-tw/404.html"),
            Lang::Es => include_str!("../pages/es/404.html"),
            Lang::Ja => include_str!("../pages/ja/404.html"),
            Lang::Ko => include_str!("../pages/ko/404.html"),
            Lang::Fr => include_str!("../pages/fr/404.html"),
            Lang::De => include_str!("../pages/de/404.html"),
            Lang::Pt => include_str!("../pages/pt/404.html"),
            Lang::It => include_str!("../pages/it/404.html"),
            Lang::Ru => include_str!("../pages/ru/404.html"),
        }
    }

    fn not_found_meta(self) -> (&'static str, &'static str) {
        match self {
            Lang::En => ("Page not found — Alcyo", "This page is not on the board. Return to the Alcyo homepage or try the browser demo."),
            Lang::Zh => ("页面未找到 — Alcyo", "你要访问的页面不在这块白板里，可以回到首页或体验浏览器演示。"),
            Lang::ZhTw => ("找不到頁面 — Alcyo", "找不到這個頁面。返回 Alcyo 首頁或體驗網頁演示。"),
            Lang::Es => ("Página no encontrada — Alcyo", "Esta página no está en la pizarra. Vuelve al inicio de Alcyo o prueba la demo web."),
            Lang::Ja => ("ページが見つかりません — Alcyo", "お探しのページは見つかりませんでした。Alcyo のホームへ戻るか、Web デモをお試しください。"),
            Lang::Ko => ("페이지를 찾을 수 없음 — Alcyo", "요청하신 페이지를 찾을 수 없습니다. Alcyo 홈으로 돌아가거나 웹 데모를 체험해 보세요."),
            Lang::Fr => ("Page introuvable — Alcyo", "Cette page n’est pas sur le tableau. Revenez à l’accueil d’Alcyo ou essayez la démo web."),
            Lang::De => ("Seite nicht gefunden — Alcyo", "Diese Seite ist nicht auf dem Board. Zurück zur Alcyo-Startseite oder direkt zur Web-Demo."),
            Lang::Pt => ("Página não encontrada — Alcyo", "Esta página não está no quadro. Volte para o início do Alcyo ou teste a demo no navegador."),
            Lang::It => ("Pagina non trovata — Alcyo", "Questa pagina non è sulla lavagna. Torna alla home di Alcyo o prova la demo nel browser."),
            Lang::Ru => ("Страница не найдена — Alcyo", "Этой страницы нет на доске. Вернитесь на главную Alcyo или попробуйте демо в браузере."),
        }
    }

    fn og_image_alt(self) -> &'static str {
        match self {
            Lang::En => "Alcyo: can a whiteboard keep up with a meeting? Words in many languages written in stroke order.",
            Lang::Zh => "Alcyo：白板跟得上开会吗？多种语言的词，按笔顺写出来。",
            Lang::ZhTw => "Alcyo：白板跟得上開會嗎？多種語言的詞彙，按筆順寫出來。",
            Lang::Es => "Alcyo: ¿puede una pizarra seguir el ritmo de una reunión? Palabras en varios idiomas escritas siguiendo el orden de los trazos.",
            Lang::Ja => "Alcyo：ホワイトボードは会議に追いつけるか？さまざまな言語の言葉が筆順どおりに描かれます。",
            Lang::Ko => "Alcyo: 화이트보드가 회의를 따라갈 수 있을까요? 여러 언어의 단어가 획순대로 그려집니다.",
            Lang::Fr => "Alcyo : un tableau blanc peut-il suivre le rythme d’une réunion ? Des mots en plusieurs langues écrits dans l’ordre des traits.",
            Lang::De => "Alcyo: Kann ein Whiteboard mit einem Meeting Schritt halten? Wörter in vielen Sprachen, in Strichreihenfolge geschrieben.",
            Lang::Pt => "Alcyo: um quadro branco consegue acompanhar uma reunião? Palavras em vários idiomas escritas na ordem dos traços.",
            Lang::It => "Alcyo: può una lavagna stare al passo con una riunione? Parole in molte lingue scritte nell’ordine dei tratti.",
            Lang::Ru => "Alcyo: успеет ли доска за встречей? Слова на разных языках, написанные по порядку штрихов.",
        }
    }

    fn updated_label(self) -> String {
        match self {
            Lang::En => format!("Updated {UPDATED}"),
            Lang::Zh => format!("更新于 {UPDATED}"),
            Lang::ZhTw => format!("更新於 {UPDATED}"),
            Lang::Es => format!("Actualizado {UPDATED}"),
            Lang::Ja => format!("{UPDATED} 更新"),
            Lang::Ko => format!("{UPDATED} 업데이트"),
            Lang::Fr => format!("Mis à jour le {UPDATED}"),
            Lang::De => format!("Aktualisiert am {UPDATED}"),
            Lang::Pt => format!("Atualizado em {UPDATED}"),
            Lang::It => format!("Aggiornato il {UPDATED}"),
            Lang::Ru => format!("Обновлено {UPDATED}"),
        }
    }
}

struct Page {
    slug: &'static str,
    lang: Lang,
    title: &'static str,
    description: &'static str,
    content: &'static str,
}

const PAGES: [Page; 31] = [
    Page {
        slug: "",
        lang: Lang::En,
        title: "Alcyo · you talk, it draws",
        description: "Alcyo is the whiteboard for meetings. It listens and draws the meeting as you talk: titles, boxes, arrows and to-dos, handwritten on a board, on your own computer. No account, no bot in the call. $1 Starter download, $29.9 one-time unlock.",
        content: include_str!("../pages/home.html"),
    },
    Page {
        slug: "demo",
        lang: Lang::En,
        title: "Web demo · Alcyo",
        description: "Two real meetings, replayed with their sound by the board engine the Alcyo app runs, stroke by stroke.",
        content: include_str!("../pages/demo.html"),
    },
    Page {
        slug: "faq",
        lang: Lang::En,
        title: "FAQ · Alcyo",
        description: "Questions about Alcyo: what it does, what it needs, which voice packs to get, and where your meetings stay.",
        content: include_str!("../pages/faq.html"),
    },
    Page {
        slug: "guide",
        lang: Lang::En,
        title: "User guide · Alcyo",
        description: "How to install Alcyo, choose voice packs, circle and crop on boards, import PDFs, export, share on your network, and use shortcuts.",
        content: include_str!("../pages/guide.html"),
    },
    Page {
        slug: "privacy",
        lang: Lang::En,
        title: "Privacy · Alcyo",
        description: "What Alcyo keeps, where, and the few times it uses the network.",
        content: include_str!("../pages/privacy.html"),
    },
    Page {
        slug: "terms",
        lang: Lang::En,
        title: "Terms · Alcyo",
        description: "The terms of using Alcyo, and the third-party models, software and fonts it is built with.",
        content: include_str!("../pages/terms.html"),
    },
    Page {
        slug: "how",
        lang: Lang::En,
        title: "How it works · Alcyo",
        description: "Follow one sentence from the room to the board: what Alcyo hears, understands and draws, second by second, and where each kind of data can go.",
        content: include_str!("../pages/how.html"),
    },
    Page {
        slug: "compare",
        lang: Lang::En,
        title: "How Alcyo compares · Alcyo",
        description: "Alcyo against Otter.ai, Fireflies.ai, Granola, Fathom, Laxis and MacWhisper: a live board, speech on your device, accounts, bots, platforms, languages and price, with sources.",
        content: include_str!("../pages/compare.html"),
    },
    Page {
        slug: "zh",
        lang: Lang::Zh,
        title: "Alcyo · 你只管说，板书它来画",
        description: "Alcyo 是开会用的白板。边听边画，将会议脉络手绘在白板上，全部在本机完成。免注册、无机器人进会，$1 下载体验，$29.9 一次买断解锁。",
        content: include_str!("../pages/zh/home.html"),
    },
    Page {
        slug: "zh/faq",
        lang: Lang::Zh,
        title: "常见问题 · Alcyo",
        description: "关于 Alcyo 的常见问题：核心能力、系统要求、语音包选择、后台悬浮以及本地数据存储位置。",
        content: include_str!("../pages/zh/faq.html"),
    },
    Page {
        slug: "zh/guide",
        lang: Lang::Zh,
        title: "使用指南 · Alcyo",
        description: "Alcyo 使用指南：安装部署、语音包配置、圈选与裁剪、导入 PDF 与论文、导出共享及常用快捷键。",
        content: include_str!("../pages/zh/guide.html"),
    },
    Page {
        slug: "zh/privacy",
        lang: Lang::Zh,
        title: "隐私政策 · Alcyo",
        description: "说明 Alcyo 本地保存的数据、联网场景及网站隐私策略。",
        content: include_str!("../pages/zh/privacy.html"),
    },
    Page {
        slug: "zh/terms",
        lang: Lang::Zh,
        title: "使用条款 · Alcyo",
        description: "Alcyo 使用说明，以及所集成的第三方模型、软件、字体与演示录音许可清单。",
        content: include_str!("../pages/zh/terms.html"),
    },
    Page {
        slug: "zh/compare",
        lang: Lang::Zh,
        title: "Alcyo 与同类工具对比 · Alcyo",
        description: "Alcyo 与 Otter.ai、Fireflies.ai、Granola、Fathom、Laxis 及 MacWhisper 的横向对比：实时白板、本地识别、账号、机器人、平台、语言与定价。",
        content: include_str!("../pages/zh/compare.html"),
    },
    Page {
        slug: "research",
        lang: Lang::En,
        title: "Research · Alcyo",
        description: "How Alcyo designs compact on-device board models, lightweight LoRA scene adapters, real-time evaluation, and multilingual live handwriting.",
        content: include_str!("../pages/research.html"),
    },
    Page {
        slug: "blog",
        lang: Lang::En,
        title: "Blog · Alcyo",
        description: "Essays on live meeting boards, Paper Studio’s margin-first design, and keeping every conversation on your own machine.",
        content: include_str!("../pages/blog.html"),
    },
    Page {
        slug: "releases",
        lang: Lang::En,
        title: "Release notes · Alcyo",
        description: "User-facing highlights from recent Alcyo desktop and iPad updates.",
        content: include_str!("../pages/releases.html"),
    },
    Page {
        slug: "pricing",
        lang: Lang::En,
        title: "Pricing · Alcyo",
        description: "Try Alcyo for $1 with 1 active meeting, or unlock every feature permanently for a $29.9 one-time buyout. No subscription.",
        content: include_str!("../pages/pricing.html"),
    },
    Page {
        slug: "zh/research",
        lang: Lang::Zh,
        title: "研究 · Alcyo",
        description: "Alcyo 在端侧板书模型、轻量 LoRA 场景插件、实时评测与多语种手写排版上的研究进展。",
        content: include_str!("../pages/zh/research.html"),
    },
    Page {
        slug: "zh/blog",
        lang: Lang::Zh,
        title: "博客 · Alcyo",
        description: "关于实时会议白板、Paper Studio 留白设计与全本机隐私理念的随笔。",
        content: include_str!("../pages/zh/blog.html"),
    },
    Page {
        slug: "zh/releases",
        lang: Lang::Zh,
        title: "更新日志 · Alcyo",
        description: "Alcyo 桌面端与 iPad 端近期版本更新亮点汇总。",
        content: include_str!("../pages/zh/releases.html"),
    },
    Page {
        slug: "zh/pricing",
        lang: Lang::Zh,
        title: "价格 · Alcyo",
        description: "1 美元下载入门版体验实时本机板书，或 29.9 美元一次买断永久解锁全部功能，无订阅。",
        content: include_str!("../pages/zh/pricing.html"),
    },
    Page {
        slug: "zh-tw",
        lang: Lang::ZhTw,
        title: "Alcyo · 你只管說，板書它來畫",
        description: "Alcyo 是開會用的白板。邊聽邊畫，將會議脈絡手繪在白板上，全部在本機完成。免註冊、無機器人進會，$1 下載體驗，$29.9 一次買斷解鎖。",
        content: include_str!("../pages/zh-tw/home.html"),
    },
    Page {
        slug: "es",
        lang: Lang::Es,
        title: "Alcyo · tú hablas, él dibuja",
        description: "Alcyo es la pizarra para tus reuniones. Escucha y dibuja la reunión mientras hablas: títulos, cajas, flechas y tareas escritas a mano en tu propio ordenador. Sin cuenta y sin bots en la llamada. Descarga por $1, desbloqueo único de $29.9.",
        content: include_str!("../pages/es/home.html"),
    },
    Page {
        slug: "ja",
        lang: Lang::Ja,
        title: "Alcyo · 話すだけで、板書ができあがる",
        description: "Alcyo は会議用のホワイトボードです。話を聞きながら見出しや図、ToDo をリアルタイムに手書き風で描画し、すべてお使いのコンピューター上で処理します。アカウント不要、会議ボット不要。$1 で開始、$29.9 買い切り。",
        content: include_str!("../pages/ja/home.html"),
    },
    Page {
        slug: "ko",
        lang: Lang::Ko,
        title: "Alcyo · 말하면 보드가 그려져요",
        description: "Alcyo는 회의를 위한 화이트보드입니다. 대화를 들으며 제목, 상자, 화살표, 할 일을 내 컴퓨터에서 실시간으로 손글씨처럼 그려 줍니다. 계정과 회의 봇 없이 $1로 시작하고 $29.9 일회성 구매로 잠금 해제하세요.",
        content: include_str!("../pages/ko/home.html"),
    },
    Page {
        slug: "fr",
        lang: Lang::Fr,
        title: "Alcyo · vous parlez, il dessine",
        description: "Alcyo est le tableau blanc pour vos réunions. Il écoute et dessine la réunion au fil de la discussion : titres, encadrés, flèches et tâches tracés à la main sur votre ordinateur. Sans compte ni bot dans l’appel. Starter $1, achat unique $29.9.",
        content: include_str!("../pages/fr/home.html"),
    },
    Page {
        slug: "de",
        lang: Lang::De,
        title: "Alcyo · du sprichst, es zeichnet",
        description: "Alcyo ist das Whiteboard für Meetings. Es hört zu und zeichnet das Meeting live mit: Titel, Boxen, Pfeile und To-dos handgeschrieben auf deinem eigenen Computer. Ohne Konto, ohne Bot im Call. $1 Starter, $29.9 Einmalkauf.",
        content: include_str!("../pages/de/home.html"),
    },
    Page {
        slug: "pt",
        lang: Lang::Pt,
        title: "Alcyo · você fala, ele desenha",
        description: "Alcyo é o quadro branco para reuniões. Ele ouve e desenha a reunião enquanto você fala: títulos, caixas, setas e tarefas manuscritas no seu próprio computador. Sem conta, sem bot na chamada. Starter $1, compra única $29.9.",
        content: include_str!("../pages/pt/home.html"),
    },
    Page {
        slug: "it",
        lang: Lang::It,
        title: "Alcyo · tu parli, lui disegna",
        description: "Alcyo è la lavagna per le riunioni. Ascolta e disegna la riunione mentre parli: titoli, riquadri, frecce e attività scritte a mano sul tuo computer. Nessun account, nessun bot in chiamata. Starter $1, acquisto unico $29.9.",
        content: include_str!("../pages/it/home.html"),
    },
    Page {
        slug: "ru",
        lang: Lang::Ru,
        title: "Alcyo · вы говорите, он рисует",
        description: "Alcyo — доска для встреч. Она слушает и рисует встречу, пока вы говорите: заголовки, блоки, стрелки и задачи от руки прямо на вашем компьютере. Без аккаунта и без бота на созвоне. Старт $1, покупка $29.9 навсегда.",
        content: include_str!("../pages/ru/home.html"),
    },
];

/// The stylesheets' bytes, so a page asks for the version it was built with: they are cached for hours, and
/// an old stylesheet under a new page draws the boards' strokes as black fills.
const SITE_CSS: &[u8] = include_bytes!("../../../landing/site.css");
const PAGES_CSS: &[u8] = include_bytes!("../../../landing/pages.css");
const ZH_CSS: &[u8] = include_bytes!("../../../landing/zh.css");

/// A short FNV-1a hash of a file, for its `?v=`.
fn version(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{:08x}", hash >> 32)
}

/// The page's slug in English: the same page in every language shares it.
fn base(page: &Page) -> &'static str {
    let prefix = page.lang.slug();
    if prefix.is_empty() {
        page.slug
    } else if page.slug == prefix {
        ""
    } else {
        page.slug.strip_prefix(prefix).and_then(|s| s.strip_prefix('/')).unwrap_or(page.slug)
    }
}

/// The same page in another language, once it is written.
fn counterpart_in(page: &Page, target: Lang) -> Option<&'static Page> {
    PAGES.iter().find(|p| p.lang == target && base(p) == base(page))
}

/// The documents: a headline, a summary beside the text with the date it was last updated, and pages.css.
fn is_document(page: &Page) -> bool {
    matches!(base(page), "faq" | "privacy" | "terms" | "guide" | "research" | "blog" | "releases" | "pricing")
}

const UPDATED: &str = "2026-12-05";
/// Where the site is published. Every page names its address there, wherever it is opened from.
const SITE: &str = "https://alcyo.app/";

/// Where each desktop package is downloaded from. One place, so the packages can move to another host.
const DOWNLOADS: [(&str, &str); 3] = [
    ("macos", "https://github.com/HsiangNianian/alcyo/releases/latest"),
    ("windows", "https://github.com/HsiangNianian/alcyo/releases/latest"),
    ("linux", "https://github.com/HsiangNianian/alcyo/releases/latest"),
];

/// The iPad app's App Store listing. Until it exists the site shows where the app is (in TestFlight) and no
/// badge: Apple's guidelines allow its badge only for a live listing. Set this at launch and
/// the iPad section shows Apple's badge, linked to the listing, and the other mentions follow.
const APP_STORE: Option<&str> = None;

/// The default board model's download, as the app's own catalog has it, so the page and the FAQ never
/// disagree with what the first start fetches.
fn board_model_size() -> String {
    let id = alcyo_models::recommended();
    let model = alcyo_models::catalog().into_iter().find(|m| m.id == id).expect("the recommended model is in the catalog");
    format!("{:.1} GB", model.size as f64 / 1e9)
}

/// The figures inlined into the "How it works" page: its two figures from scripts/site-how.py, the result charts and
/// the privacy matrix from scripts/site-figures.py; and the icon sprite every page shares (scripts/site-sprite.py: the app's own icons, three platform logos from Phosphor, Apple's badge).
const FIGURES: [(&str, &str); 8] = [
    ("how-relay", include_str!("../pages/figs/how-relay.html")),
    ("how-score", include_str!("../pages/figs/how-score.html")),
    ("how-sprite", include_str!("../pages/figs/how-sprite.html")),
    ("c-delay", include_str!("../pages/figs/c-delay.svg.html")),
    ("c-people", include_str!("../pages/figs/c-people.svg.html")),
    ("c-words", include_str!("../pages/figs/c-words.svg.html")),
    ("c-board", include_str!("../pages/figs/c-board.svg.html")),
    ("privacy", include_str!("../pages/figs/privacy.svg.html")),
];
const SPRITE: &str = include_str!("../pages/figs/sprite.svg.html");

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// How deep a page is: none for the home page, one for /faq/ and /zh/, two for /zh/faq/.
fn depth(page: &Page) -> usize {
    if page.slug.is_empty() {
        0
    } else {
        page.slug.matches('/').count() + 1
    }
}

/// The way from a page to the site's root, where every asset is.
fn root(page: &Page) -> String {
    match depth(page) {
        0 => "./".to_owned(),
        n => "../".repeat(n),
    }
}

/// The way from a page to the home page in its own language: none on the home page itself.
fn home(page: &Page) -> String {
    let home_depth = usize::from(!page.lang.slug().is_empty());
    "../".repeat(depth(page) - home_depth)
}

/// The way from one page to another.
fn link(from: &Page, to: &Page) -> String {
    if to.slug.is_empty() {
        root(from)
    } else {
        format!("{}{}/", if depth(from) == 0 { String::new() } else { root(from) }, to.slug)
    }
}

const LANG_CHEV: &str = r##"<svg class="lang-chev" viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 6.5 8 10l3.5-3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;
const LANG_CHECK: &str = r##"<svg class="lang-check" viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 8.5 3 3 6-6.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

fn lang_picker_html(current: Lang, href_for: impl Fn(Lang) -> String) -> String {
    let mut items = String::new();
    for lang in Lang::ALL {
        let code = lang.code();
        let label = lang.label();
        let flag = lang.flag_svg();
        if lang == current {
            items.push_str(&format!(
                r#"<a class="lang-opt" role="menuitemradio" href="{href}" lang="{code}" data-lang="{code}" aria-current="page" aria-checked="true">{flag}<span>{label}</span>{LANG_CHECK}</a>"#,
                href = href_for(lang),
            ));
        } else {
            items.push_str(&format!(
                r#"<a class="lang-opt" role="menuitemradio" href="{href}" lang="{code}" hreflang="{code}" data-lang="{code}" aria-checked="false">{flag}<span>{label}</span></a>"#,
                href = href_for(lang),
            ));
        }
    }
    format!(
        r#"<div class="lang-picker" data-lang-picker><button class="lang-trigger" type="button" aria-haspopup="menu" aria-expanded="false" aria-label="{aria}">{flag}<span class="lang-label">{label}</span>{LANG_CHEV}</button><div class="lang-menu" role="menu" aria-label="{aria}" hidden>{items}</div></div>"#,
        aria = current.aria_label(),
        flag = current.flag_svg(),
        label = current.label(),
    )
}

/// Upward-opening language selector in the footer: links to the same page in the target language, or to that
/// language's home page when the current page is English-only. It never redirects automatically.
fn lang_switch(page: &Page) -> String {
    lang_picker_html(page.lang, |target| {
        if target == page.lang {
            "./".to_owned()
        } else {
            let target_home = PAGES.iter().find(|p| p.lang == target && base(p).is_empty()).expect("a home page in each language");
            link(page, counterpart_in(page, target).unwrap_or(target_home))
        }
    })
}

fn lang_switch_abs(current: Lang) -> String {
    lang_picker_html(current, |target| {
        if target.slug().is_empty() {
            "/404.html".to_owned()
        } else {
            format!("/{}/404.html", target.slug())
        }
    })
}

/// The iPad section's call: Apple's badge, linked, once there is a listing; until then, an honest status.
fn app_store_badge(listing: Option<&str>, lang: Lang) -> String {
    let (badge_aria, req, status_b, steps_aria, built, cta) = match lang {
        Lang::En => ("Download on the App Store", "iPadOS 17 or later", "In TestFlight now", "Where the iPad app is", "Built", "Request TestFlight access →"),
        Lang::Zh => ("在 App Store 下载", "需要 iPadOS 17 或更高版本", "正在 TestFlight 测试", "iPad 版开发进度", "开发完成", "申请 TestFlight 资格 →"),
        Lang::ZhTw => ("在 App Store 下載", "需要 iPadOS 17 或更高版本", "正在 TestFlight 測試", "iPad 版開發進度", "開發完成", "申請 TestFlight 資格 →"),
        Lang::Es => ("Descargar en el App Store", "iPadOS 17 o posterior", "En TestFlight ahora", "Estado de la app para iPad", "Listo", "Solicitar acceso a TestFlight →"),
        Lang::Ja => ("App Store からダウンロード", "iPadOS 17 以降が必要", "TestFlight でテスト中", "iPad 版の進捗", "開発完了", "TestFlight への参加を申し込む →"),
        Lang::Ko => ("App Store에서 다운로드", "iPadOS 17 이상 필요", "TestFlight에서 테스트 중", "iPad 앱 진행 상황", "개발 완료", "TestFlight 참여 요청 →"),
        Lang::Fr => ("Télécharger dans l’App Store", "iPadOS 17 ou ultérieur", "Actuellement sur TestFlight", "Avancement de l’app iPad", "Prêt", "Demander l’accès TestFlight →"),
        Lang::De => ("Laden im App Store", "iPadOS 17 oder neuer", "Jetzt in TestFlight", "Stand der iPad-App", "Fertig", "TestFlight-Zugang anfragen →"),
        Lang::Pt => ("Baixar na App Store", "Requer iPadOS 17 ou posterior", "Em TestFlight agora", "Andamento do app para iPad", "Pronto", "Solicitar acesso ao TestFlight →"),
        Lang::It => ("Scarica su App Store", "iPadOS 17 o successivo", "Ora su TestFlight", "Stato dell’app per iPad", "Pronta", "Richiedi accesso a TestFlight →"),
        Lang::Ru => ("Загрузите в App Store", "iPadOS 17 или новее", "Сейчас в TestFlight", "Этап разработки для iPad", "Готово", "Запросить доступ к TestFlight →"),
    };
    match listing {
        Some(url) => format!(
            r##"<div class="ipad-get"><a class="appstore" href="{url}"><svg class="badge-art" viewBox="0 0 119.66407 40" role="img" aria-label="{badge_aria}"><use href="#appstore-badge"/></svg></a><span class="ipad-req">{req}</span></div>"##
        ),
        None => format!(
            r##"<div class="ipad-status"><span class="sq"><svg class="ic"><use href="#i-ipad"/></svg></span><span><b>{status_b}</b><span>{req}</span></span></div>
        <ol class="steps" aria-label="{steps_aria}"><li class="done"><svg class="ic"><use href="#i-check"/></svg>{built}</li><li class="now" aria-current="step">TestFlight</li><li>App Store</li></ol>
        <a class="tf-req mono" href="mailto:support@alcyo.app?subject=Alcyo%20iPad%20TestFlight">{cta}</a>"##
        ),
    }
}

/// The short mentions of the iPad app elsewhere on the page: in the opening's fine print, and under the
/// downloads.
fn ipad_mentions(listing: Option<&str>, lang: Lang) -> (&'static str, String) {
    match (listing, lang) {
        (Some(url), Lang::En) => ("iPad on the App Store", format!(r#"On iPad? <a href="{url}">Get it on the App Store.</a>"#)),
        (None, Lang::En) => ("iPad in TestFlight", "On iPad? It’s being tested in TestFlight.".to_owned()),
        (Some(url), Lang::Zh) => ("iPad 版已上架 App Store", format!(r#"用 iPad？<a href="{url}">在 App Store 下载。</a>"#)),
        (None, Lang::Zh) => ("iPad 版正在 TestFlight 测试", "用 iPad？它正在 TestFlight 测试。".to_owned()),
        (Some(url), Lang::ZhTw) => ("iPad 版已上架 App Store", format!(r#"用 iPad？<a href="{url}">在 App Store 下載。</a>"#)),
        (None, Lang::ZhTw) => ("iPad 版正在 TestFlight 測試", "用 iPad？它正在 TestFlight 測試。".to_owned()),
        (Some(url), Lang::Es) => ("iPad en el App Store", format!(r#"¿Usas iPad? <a href="{url}">Consíguelo en el App Store.</a>"#)),
        (None, Lang::Es) => ("iPad en TestFlight", "¿Usas iPad? Está en pruebas en TestFlight.".to_owned()),
        (Some(url), Lang::Ja) => ("iPad 版は App Store で配信中", format!(r#"iPad をお使いですか？<a href="{url}">App Store で入手できます。</a>"#)),
        (None, Lang::Ja) => ("iPad 版は TestFlight でテスト中", "iPad をお使いですか？TestFlight でテスト中です。".to_owned()),
        (Some(url), Lang::Ko) => ("iPad 버전 App Store 출시", format!(r#"iPad를 쓰시나요? <a href="{url}">App Store에서 받아 보세요.</a>"#)),
        (None, Lang::Ko) => ("iPad 버전 TestFlight 테스트 중", "iPad를 쓰시나요? TestFlight에서 테스트 중입니다.".to_owned()),
        (Some(url), Lang::Fr) => ("iPad sur l’App Store", format!(r#"Sur iPad ? <a href="{url}">Téléchargez-la sur l’App Store.</a>"#)),
        (None, Lang::Fr) => ("iPad sur TestFlight", "Sur iPad ? L’app est en test sur TestFlight.".to_owned()),
        (Some(url), Lang::De) => ("iPad im App Store", format!(r#"Auf dem iPad? <a href="{url}">Im App Store laden.</a>"#)),
        (None, Lang::De) => ("iPad in TestFlight", "Auf dem iPad? Die App wird gerade in TestFlight getestet.".to_owned()),
        (Some(url), Lang::Pt) => ("iPad na App Store", format!(r#"No iPad? <a href="{url}">Baixe na App Store.</a>"#)),
        (None, Lang::Pt) => ("iPad no TestFlight", "No iPad? Está em teste no TestFlight.".to_owned()),
        (Some(url), Lang::It) => ("iPad su App Store", format!(r#"Su iPad? <a href="{url}">Scaricalo su App Store.</a>"#)),
        (None, Lang::It) => ("iPad su TestFlight", "Su iPad? È in prova su TestFlight.".to_owned()),
        (Some(url), Lang::Ru) => ("iPad в App Store", format!(r#"На iPad? <a href="{url}">Скачайте в App Store.</a>"#)),
        (None, Lang::Ru) => ("iPad в TestFlight", "На iPad? Идёт тестирование в TestFlight.".to_owned()),
    }
}

/// Fills the shared placeholders: links relative to the page, downloads, figures and the badge.
fn fill(page: &Page, text: &str, assets: &Assets) -> String {
    let mut out = text.replace("{{ root }}", &root(page)).replace("{{ home }}", &home(page)).replace("{{ lang-switch }}", &lang_switch(page));
    for (key, url) in DOWNLOADS {
        out = out.replace(&format!("{{{{ dl:{key} }}}}"), url);
    }
    for (name, svg) in FIGURES {
        out = out.replace(&format!("{{{{ fig:{name} }}}}"), svg.trim());
    }
    out = out.replace("{{ version }}", env!("CARGO_PKG_VERSION"));
    out = fill_listing(&out, APP_STORE, page.lang).replace("{{ board-model }}", &board_model_size());
    fill_sizes(&out, assets)
}

fn fill_listing(text: &str, listing: Option<&str>, lang: Lang) -> String {
    let (short, line) = ipad_mentions(listing, lang);
    text.replace("{{ appstore }}", &app_store_badge(listing, lang)).replace("{{ ipad-short }}", short).replace("{{ ipad-line }}", &line)
}

/// The motion's markup, written at build time so the page reads the same without JavaScript. Each line of a
/// display headline gets an inner span that can rise inside its own clip.
fn headline_lines(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 512);
    let mut rest = html;
    while let Some(start) = rest.find(r#"class="display""#) {
        let Some(open_end) = rest[start..].find('>').map(|i| start + i + 1) else { break };
        let Some(close) = rest[open_end..].find("</h").map(|i| open_end + i) else { break };
        out.push_str(&rest[..open_end]);
        let mut inner = rest[open_end..close].to_owned();
        for tag in ["span", "em"] {
            inner = inner.replace(&format!("<{tag}>"), &format!(r#"<{tag} class="l"><span>"#)).replace(&format!("</{tag}>"), &format!("</span></{tag}>"));
        }
        out.push_str(&inner);
        rest = &rest[close..];
    }
    out.push_str(rest);
    out
}

/// A document's summary beside it, with the date it was last updated.
fn dated(page: &Page, content: String) -> String {
    if !is_document(page) {
        return content;
    }
    let updated = page.lang.updated_label();
    content.replacen("</aside>", &format!(r#"<p class="updated">{updated}</p></aside>"#), 1)
}

/// The page's own address on the published site, as `https://alcyo.app/faq/`.
fn canonical(page: &Page) -> String {
    if page.slug.is_empty() {
        SITE.to_owned()
    } else {
        format!("{SITE}{}/", page.slug)
    }
}

/// The page's canonical address, and what a link to it shows when it is shared.
fn social(page: &Page) -> String {
    let url = canonical(page);
    // Alternate links for every translated version of this page, with English as x-default.
    let translations: Vec<&'static Page> = Lang::ALL.iter().filter_map(|&l| counterpart_in(page, l)).collect();
    let alternates = if translations.len() > 1 {
        let mut out = String::new();
        for other in &translations {
            out.push_str(&format!("\n  <link rel=\"alternate\" hreflang=\"{}\" href=\"{}\">", other.lang.code(), canonical(other)));
        }
        if let Some(en) = translations.iter().find(|p| p.lang == Lang::En) {
            out.push_str(&format!("\n  <link rel=\"alternate\" hreflang=\"x-default\" href=\"{}\">", canonical(en)));
        }
        out
    } else {
        String::new()
    };
    let locale = page.lang.og_locale();
    let image_alt = page.lang.og_image_alt();
    format!(
        r#"<link rel="canonical" href="{url}">{alternates}
  <meta property="og:type" content="website">
  <meta property="og:locale" content="{locale}">
  <meta property="og:site_name" content="Alcyo">
  <meta property="og:url" content="{url}">
  <meta property="og:title" content="{title}">
  <meta property="og:description" content="{description}">
  <meta property="og:image" content="{SITE}og.png">
  <meta property="og:image:width" content="1200">
  <meta property="og:image:height" content="630">
  <meta property="og:image:alt" content="{image_alt}">
  <meta name="twitter:card" content="summary_large_image">
  <meta name="twitter:image" content="{SITE}og.png">"#,
        title = escape(page.title),
        description = escape(page.description),
    )
}

const SITE_CHROME_SCRIPT: &str = r#"<script>(function(){var n=document.getElementById('nav');if(n){var s=null,q=false,u=function(){q=false;var v=scrollY>24;if(v!==s){s=v;n.classList.toggle('solid',v)}};u();addEventListener('scroll',function(){if(!q){q=true;requestAnimationFrame(u)}},{passive:true});var b=document.getElementById('nav-menu-btn'),d=document.getElementById('nav-drawer');if(b&&d){var c=function(o){n.classList.toggle('open',o);b.setAttribute('aria-expanded',String(o))};b.addEventListener('click',function(){c(!n.classList.contains('open'))});d.addEventListener('click',function(e){if(e.target.closest('a'))c(false)});document.addEventListener('click',function(e){if(n.classList.contains('open')&&!n.contains(e.target))c(false)});addEventListener('keydown',function(e){if(e.key==='Escape'&&n.classList.contains('open')){c(false);b.focus()}})}var nd=n.querySelector('[data-nav-dock]');if(nd){var sh=nd.querySelector('.nav-shell'),lk=nd.querySelector('.links'),hl=nd.querySelector('.nav-hl'),mg=nd.querySelector('.nav-mega'),tr=Array.from(nd.querySelectorAll('[data-nav-panel]')),pn=Array.from(nd.querySelectorAll('[data-panel]')),allItems=Array.from(nd.querySelectorAll('.links > a, .links > .nav-trig')),idx={product:0,learn:1},natW={product:600,learn:550},cur='',tm=0,closedW=0;var syncClosedW=function(){if(!lk||!sh)return;var w=Math.ceil(lk.getBoundingClientRect().width)+2;if(w>0){closedW=w;if(!cur)sh.style.setProperty('--shell-w',closedW+'px')}};var moveHl=function(el){if(!hl||!el)return;var x=el.offsetLeft+'px',w=el.offsetWidth+'px';if(!hl.classList.contains('is-on')){hl.classList.add('no-slide');hl.style.setProperty('--hl-x',x);hl.style.setProperty('--hl-w',w);void hl.offsetWidth;hl.classList.remove('no-slide');hl.classList.add('is-on')}else{hl.style.setProperty('--hl-x',x);hl.style.setProperty('--hl-w',w)}};var hideHl=function(){if(hl)hl.classList.remove('is-on')};var setN=function(id,retFocus){clearTimeout(tm);var prev=cur;cur=id||'';if(!closedW)syncClosedW();if(!cur){nd.classList.remove('has-menu');if(mg){mg.style.setProperty('--mega-h','0px');mg.inert=true;mg.setAttribute('aria-hidden','true')}if(sh&&closedW)sh.style.setProperty('--shell-w',closedW+'px');tr.forEach(function(btn){btn.classList.remove('is-open');btn.setAttribute('aria-expanded','false')});pn.forEach(function(el){el.classList.remove('is-active')});hideHl();if(retFocus&&prev){var bt=tr.find(function(x){return x.dataset.navPanel===prev});if(bt)bt.focus()}return}var nextP=pn.find(function(el){return el.dataset.panel===cur}),prevP=prev?pn.find(function(el){return el.dataset.panel===prev}):null,bt=tr.find(function(x){return x.dataset.navPanel===cur});if(!nextP)return;var maxW=Math.max(320,innerWidth-36),openW=Math.min(maxW,Math.max(closedW||0,560,natW[cur]||580));nextP.style.setProperty('--panel-w',openW+'px');var h=Math.ceil(nextP.offsetHeight);if(prev&&prev!==cur){var dir=idx[cur]>idx[prev]?1:-1;nextP.classList.toggle('from-right',dir>0);nextP.classList.toggle('from-left',dir<0);if(prevP){prevP.classList.toggle('from-left',dir>0);prevP.classList.toggle('from-right',dir<0)}void nextP.offsetWidth}else{nextP.classList.remove('from-left','from-right')}if(sh)sh.style.setProperty('--shell-w',openW+'px');if(mg){mg.style.setProperty('--mega-h',h+'px');mg.inert=false;mg.setAttribute('aria-hidden','false')}nd.classList.add('has-menu');tr.forEach(function(btn){var on=btn.dataset.navPanel===cur;btn.classList.toggle('is-open',on);btn.setAttribute('aria-expanded',String(on))});pn.forEach(function(el){el.classList.toggle('is-active',el===nextP)});if(bt)moveHl(bt)};syncClosedW();if(document.fonts&&document.fonts.ready)document.fonts.ready.then(syncClosedW);addEventListener('resize',function(){syncClosedW();if(cur){var cp=pn.find(function(el){return el.dataset.panel===cur});if(cp&&sh&&mg){var openW=Math.min(Math.max(320,innerWidth-36),Math.max(closedW||0,560,natW[cur]||580));cp.style.setProperty('--panel-w',openW+'px');sh.style.setProperty('--shell-w',openW+'px');mg.style.setProperty('--mega-h',Math.ceil(cp.offsetHeight)+'px')}}},{passive:true});allItems.forEach(function(el){el.addEventListener('pointerenter',function(e){if(e.pointerType!=='touch')moveHl(el)});el.addEventListener('focus',function(){moveHl(el)})});tr.forEach(function(btn){btn.addEventListener('pointerenter',function(e){if(e.pointerType!=='touch'){if(cur!==btn.dataset.navPanel){btn.dataset.hoverAt=String(Date.now());setN(btn.dataset.navPanel,false)}}});btn.addEventListener('click',function(e){var id=btn.dataset.navPanel,ha=Number(btn.dataset.hoverAt||0);btn.dataset.hoverAt='0';if(e.detail>0&&cur===id&&Date.now()-ha<450)return;setN(cur===id?'':id,false)})});Array.from(nd.querySelectorAll('.links > a')).forEach(function(a){a.addEventListener('pointerenter',function(e){if(e.pointerType!=='touch'&&cur){clearTimeout(tm);tm=setTimeout(function(){setN('',false);moveHl(a)},90)}})});if(sh){sh.addEventListener('pointerenter',function(){clearTimeout(tm)});sh.addEventListener('pointerleave',function(e){if(e.pointerType!=='touch'){if(cur){clearTimeout(tm);tm=setTimeout(function(){setN('',false)},160)}else{hideHl()}}})}if(mg){mg.addEventListener('click',function(e){if(e.target.closest('a'))setN('',false)})}document.addEventListener('click',function(e){if(cur&&!nd.contains(e.target))setN('',false)});addEventListener('keydown',function(e){if(e.key==='Escape'&&cur)setN('',true)})}}var p=document.querySelector('[data-lang-picker]');if(p){var t=p.querySelector('.lang-trigger'),m=p.querySelector('.lang-menu'),items=Array.from(m?m.querySelectorAll('.lang-opt'):[]);var setP=function(o,focus){p.classList.toggle('open',o);if(m)m.hidden=!o;if(t)t.setAttribute('aria-expanded',String(o));if(o&&focus){var cur=m.querySelector('[aria-current="page"]')||items[0];if(cur)cur.focus({preventScroll:true})}};if(t&&m){t.addEventListener('click',function(){setP(m.hidden,false)});t.addEventListener('keydown',function(e){if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();setP(true,true)}});m.addEventListener('keydown',function(e){var i=items.indexOf(document.activeElement);if(e.key==='ArrowDown'){e.preventDefault();items[(i+1)%items.length].focus()}else if(e.key==='ArrowUp'){e.preventDefault();items[(i-1+items.length)%items.length].focus()}else if(e.key==='Home'){e.preventDefault();items[0].focus()}else if(e.key==='End'){e.preventDefault();items[items.length-1].focus()}});m.addEventListener('click',function(e){if(e.target.closest('a'))setP(false,false)});document.addEventListener('click',function(e){if(!m.hidden&&!p.contains(e.target))setP(false,false)});addEventListener('keydown',function(e){if(e.key==='Escape'&&!m.hidden){setP(false,false);t.focus()}})}}})()</script>"#;

const SITE_INK_SCRIPT: &str = concat!("<script>", include_str!("../pages/ink.js"), "</script>");

fn render(page: &Page, bundled_head: &str, bundled_body: &str, assets: &Assets) -> String {
    let prefix = root(page);
    // Every page opens on a headline in the display face over a line of DM Sans, so those load first.
    let preload = format!(
        r#"<link rel="preload" href="{prefix}fonts/alcyo-display-black.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="preload" href="{prefix}fonts/alcyo-display-italic.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="preload" href="{prefix}fonts/dm-sans-latin-wght-normal.woff2" as="font" type="font/woff2" crossorigin>"#
    );
    let mut document_style = if is_document(page) { format!(r#"<link rel="stylesheet" href="{prefix}pages.css?v={}">"#, version(PAGES_CSS)) } else { String::new() };
    // The Chinese pages set their headlines in Song and the red line in Kai, from subsets that only they load.
    if page.lang == Lang::Zh {
        document_style += &format!(
            r#"
  <link rel="preload" href="{prefix}fonts/zh-song-subset.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="preload" href="{prefix}fonts/zh-kai-subset.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="{prefix}zh.css?v={}">"#,
            version(ZH_CSS)
        );
    }
    let nav_script = SITE_CHROME_SCRIPT;
    let reveal_script = if base(page).is_empty() {
        concat!("<script>", include_str!("../pages/home.js"), "</script>")
    } else {
        ""
    };
    let css_version = version(SITE_CSS);
    let content = headline_lines(&dated(page, fill(page, page.content, assets)));
    let is_home = base(page).is_empty();
    let head_boot = if is_home {
        r#"<script>(function(c){c.add('js');if(/[?&]t=/.test(location.search))c.add('still');else if(!(window.matchMedia&&matchMedia('(prefers-reduced-motion: reduce)').matches)&&innerWidth>=680)c.add('ad-draft')})(document.documentElement.classList)</script>"#
    } else {
        r#"<script>(function(c){c.add('js');if(/[?&]t=/.test(location.search))c.add('still')})(document.documentElement.classList)</script>"#
    };
    let page_loader = r#"<div class="page-loader" id="page-loader" aria-hidden="true"><div class="pl-mark"><svg class="pl-svg" viewBox="0 0 28 28" width="68" height="68" fill="none"><path class="pl-guide" d="M5 21c3-9 6-14 9-14s4 6 1 10-8 3-6-1 8-4 14 1"/><path class="pl-stroke" pathLength="100" d="M5 21c3-9 6-14 9-14s4 6 1 10-8 3-6-1 8-4 14 1"/></svg><span class="pl-word">Alcyo</span></div></div>
<script>(function(){var emit=function(){window.__alcyoLoaderDone=true;dispatchEvent(new Event('alcyo:loader-done'))},el=document.getElementById('page-loader');if(!el){emit();return}var rm=document.documentElement.classList.contains('still')||(window.matchMedia&&matchMedia('(prefers-reduced-motion: reduce)').matches);if(rm){el.remove();emit();return}var t0=Date.now(),gone=false,done=function(){if(gone)return;gone=true;el.classList.add('is-done');emit();var end=function(){el.remove()};el.addEventListener('transitionend',end,{once:true});setTimeout(end,450)},kick=function(){setTimeout(done,Math.max(0,460-(Date.now()-t0)))};if(document.readyState==='loading'){document.addEventListener('DOMContentLoaded',kick,{once:true})}else{kick()}setTimeout(done,1100)})()</script>"#;
    format!(
        r##"<!doctype html>
<html lang="{lang}">
<head>
  <meta charset="UTF-8">
  {head_boot}
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <title>{title}</title>
  <meta name="description" content="{description}">
  {social}
  <meta name="theme-color" content="#f5f3ee">
  <noscript><style>.page-loader{{display:none!important}}</style></noscript>
  <link rel="icon" href="{prefix}favicon.ico" sizes="48x48">
  <link rel="icon" href="{prefix}favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="{prefix}apple-touch-icon.png">
  {preload}
  <link rel="stylesheet" href="{prefix}site.css?v={css_version}">
  {document_style}
  {bundled_head}
</head>
<body class="page-{kind}">
{page_loader}
{SPRITE}
{nav}
{content}
{footer}
{nav_script}{SITE_INK_SCRIPT}{reveal_script}
{bundled_body}
</body>
</html>
"##,
        title = escape(page.title),
        description = escape(page.description),
        social = social(page),
        lang = page.lang.code(),
        kind = if base(page).is_empty() { "home" } else { base(page) },
        nav = fill(page, page.lang.nav_html(), assets),
        footer = fill(page, page.lang.footer_html(), assets),
    )
}

fn render_not_found(lang: Lang, assets: &Assets) -> String {
    let (title, description) = lang.not_found_meta();
    let raw_content = lang.not_found_html();
    let raw_nav = lang.nav_html();
    let raw_footer = lang.footer_html();
    let home_href = if lang.slug().is_empty() { "/".to_owned() } else { format!("/{}/", lang.slug()) };
    let lang_sw = lang_switch_abs(lang);
    let zh_assets = if lang == Lang::Zh {
        format!(
            r#"
  <link rel="preload" href="/fonts/zh-song-subset.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="preload" href="/fonts/zh-kai-subset.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="/zh.css?v={}">"#,
            version(ZH_CSS)
        )
    } else {
        String::new()
    };
    let fill_abs = |text: &str| {
        let mut out = text
            .replace("{{ root }}", "/")
            .replace("{{ home }}", &home_href)
            .replace("{{ lang-switch }}", &lang_sw)
            .replace("{{ version }}", env!("CARGO_PKG_VERSION"));
        for (key, url) in DOWNLOADS {
            out = out.replace(&format!("{{{{ dl:{key} }}}}"), url);
        }
        out = fill_listing(&out, APP_STORE, lang).replace("{{ board-model }}", &board_model_size());
        fill_sizes(&out, assets)
    };
    let nav_script = SITE_CHROME_SCRIPT;
    let page_loader = r#"<div class="page-loader" id="page-loader" aria-hidden="true"><div class="pl-mark"><svg class="pl-svg" viewBox="0 0 28 28" width="68" height="68" fill="none"><path class="pl-guide" d="M5 21c3-9 6-14 9-14s4 6 1 10-8 3-6-1 8-4 14 1"/><path class="pl-stroke" pathLength="100" d="M5 21c3-9 6-14 9-14s4 6 1 10-8 3-6-1 8-4 14 1"/></svg><span class="pl-word">Alcyo</span></div></div>
<script>(function(){var emit=function(){window.__alcyoLoaderDone=true;dispatchEvent(new Event('alcyo:loader-done'))},el=document.getElementById('page-loader');if(!el){emit();return}var rm=document.documentElement.classList.contains('still')||(window.matchMedia&&matchMedia('(prefers-reduced-motion: reduce)').matches);if(rm){el.remove();emit();return}var t0=Date.now(),gone=false,done=function(){if(gone)return;gone=true;el.classList.add('is-done');emit();var end=function(){el.remove()};el.addEventListener('transitionend',end,{once:true});setTimeout(end,450)},kick=function(){setTimeout(done,Math.max(0,760-(Date.now()-t0)))};if(document.readyState==='loading'){document.addEventListener('DOMContentLoaded',kick,{once:true})}else{kick()}setTimeout(done,1400)})()</script>"#;
    let css_version = version(SITE_CSS);
    let content = headline_lines(&fill_abs(raw_content));
    format!(
        r##"<!doctype html>
<html lang="{lang_code}">
<head>
  <meta charset="UTF-8">
  <script>(function(c){{c.add('js');if(/[?&]t=/.test(location.search))c.add('still')}})(document.documentElement.classList)</script>
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <title>{title}</title>
  <meta name="description" content="{description}">
  <meta name="robots" content="noindex">
  <meta name="theme-color" content="#f5f3ee">
  <noscript><style>.page-loader{{display:none!important}}</style></noscript>
  <link rel="icon" href="/favicon.ico" sizes="48x48">
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
  <link rel="preload" href="/fonts/alcyo-display-black.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="preload" href="/fonts/alcyo-display-italic.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="preload" href="/fonts/dm-sans-latin-wght-normal.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="/site.css?v={css_version}">{zh_assets}
</head>
<body class="page-404">
{page_loader}
{SPRITE}
{nav}
{content}
{footer}
{nav_script}{SITE_INK_SCRIPT}
</body>
</html>
"##,
        lang_code = lang.code(),
        title = escape(title),
        description = escape(description),
        nav = fill_abs(raw_nav),
        footer = fill_abs(raw_footer),
    )
}

fn contents<'a>(html: &'a str, tag: &str) -> io::Result<&'a str> {
    html.split_once(&format!("<{tag}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{tag}>")))
        .map(|(content, _)| content)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Trunk output has no complete {tag} element"),
            )
        })
}

fn generate(staging: &Path, entry: &Path, assets: &Assets) -> io::Result<()> {
    let page = if entry.ends_with("demo/index.html") {
        &PAGES[1]
    } else {
        &PAGES[0]
    };
    let index = staging.join("index.html");
    let bundle = fs::read_to_string(&index)?;
    // Preserve hashed asset URLs, integrity attributes and Trunk's development reload script verbatim.
    let (head, body) = (contents(&bundle, "head")?, contents(&bundle, "body")?);
    let html = render(page, head, body, assets);
    fs::write(index, html)?;
    if page.slug.is_empty() {
        for page in &PAGES[2..] {
            let dir = staging.join(page.slug);
            fs::create_dir_all(&dir)?;
            // The home page in another language runs the same WebAssembly, one folder down.
            let html = if base(page).is_empty() { render(page, &one_down(head), &one_down(body), assets) } else { render(page, "", "", assets) };
            fs::write(dir.join("index.html"), html)?;
        }
        fs::write(staging.join("404.html"), render_not_found(Lang::En, assets))?;
        for lang in Lang::ALL {
            if !lang.slug().is_empty() {
                let dir = staging.join(lang.slug());
                fs::create_dir_all(&dir)?;
                fs::write(dir.join("404.html"), render_not_found(lang, assets))?;
            }
        }
    }
    Ok(())
}

/// Trunk's links to the bundle, made for a page one folder below the root.
fn one_down(html: &str) -> String {
    html.replace("\"./", "\"../").replace("'./", "'../")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let staging = env::var("TRUNK_STAGING_DIR")?;
    let entry = env::var("TRUNK_HTML_FILE")?;
    let entry = Path::new(&entry);
    // Only the home page shows the downloads.
    let assets = if entry.ends_with("demo/index.html") { Assets::new() } else { release_assets()? };
    generate(Path::new(&staging), entry, &assets)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_have_complete_static_content_and_relative_navigation() {
        for page in &PAGES {
            let html = render(page, "", "", &Assets::new());
            assert!(html.contains(&format!("<title>{}</title>", escape(page.title))));
            assert!(html.contains("<h1"), "{} has a heading", page.slug);
            assert!(!html.contains("{{ ") && !html.contains(" }}"), "{} has every placeholder filled", page.slug);
            assert_eq!(html.matches(&format!("<html lang=\"{}\">", page.lang.code())).count(), 1, "{} says its language", page.slug);
            let header = html.split_once("</header>").expect("has header").0;
            let footer = html.split_once(r#"<footer class="foot">"#).expect("has footer").1;
            assert!(!header.contains("lang-picker") && !header.contains("lang-sw") && !header.contains("drawer-lang"), "{} keeps language picker out of nav", page.slug);
            assert!(header.contains("data-nav-dock") && header.contains(r#"class="nav-hl""#) && header.contains(r#"data-nav-panel="product""#) && header.contains(r#"data-nav-panel="learn""#), "{} has expanding pill nav", page.slug);
            assert!(footer.contains("data-lang-picker") && footer.matches(r#"class="lang-opt""#).count() == Lang::ALL.len(), "{} has 11-language footer picker", page.slug);
            // The old name never comes back.
            assert!(!html.to_lowercase().contains(&["board", "cast"].concat()), "{} names the old product", page.slug);
            assert!(html.contains(r#"<header class="nav" id="nav">"#) && html.contains(r#"<footer class="foot">"#));
            assert!(html.contains(r#"<symbol id="appstore-badge""#));
            let url = if page.slug.is_empty() { "https://alcyo.app/".to_owned() } else { format!("https://alcyo.app/{}/", page.slug) };
            assert!(html.contains(&format!(r#"<link rel="canonical" href="{url}">"#)));
            assert!(html.contains(&format!(r#"<meta property="og:url" content="{url}">"#)));
            assert!(html.contains(r#"<meta property="og:image" content="https://alcyo.app/og.png">"#));
            assert!(html.contains(r#"<meta name="twitter:image" content="https://alcyo.app/og.png">"#) && html.contains(r#"og:image:width" content="1200""#));
            // Links go to the page in the page's own language once it is translated: the Chinese pages have their
            // own privacy, terms, FAQ and comparison, and link the English "how it works".
            let own = if page.lang == Lang::Zh { home(page) } else { root(page) };
            assert!(html.contains(&format!("href=\"{own}privacy/\"")) && html.contains(&format!("href=\"{own}terms/\"")), "{} links its privacy and terms", page.slug);
            // Alcyo is not presented as open source: no repository, issues, changelog or license of its own.
            for gone in ["/issues", "CHANGELOG", "MIT license", "HsiangNianian/alcyo/blob", "github.com/HsiangNianian/alcyo\"", "works offline", "gmail.com"] {
                assert!(!html.contains(gone), "{} mentions {gone}", page.slug);
            }
            // Only the home page and the demo run the WebAssembly; nothing else may wait on it to appear.
            if !matches!(base(page), "" | "demo") {
                assert!(!html.contains("type=\"module\"") && !html.contains("data-reveal"), "{} is complete without scripts", page.slug);
            }
            if is_document(page) {
                let updated = page.lang.updated_label();
                assert!(html.contains(&format!(r#"<p class="updated">{updated}</p></aside>"#)));
            }
            // Only the Chinese (Simplified) pages load the Simplified Chinese headline subsets.
            assert_eq!(html.contains("zh.css") || html.contains("zh-song-subset"), page.lang == Lang::Zh, "{} and the Chinese fonts", page.slug);
            assert!(html.contains(&format!("href=\"{}how/\"", root(page))) && html.contains(&format!("href=\"{own}compare/\"")));
            // Unified pricing everywhere: $1 Starter download + $29.9 one-time buyout, no stale beta or free-download wording.
            for other in ["Free during beta", "free during beta", "current terms", "测试期间免费", "现行条款", "Free to download", "当前版本免费", "免费下载"] {
                assert!(!html.contains(other), "{} names stale pricing: {other}", page.slug);
            }
        }
        let page = |slug: &str| render(PAGES.iter().find(|p| p.slug == slug).unwrap(), "", "", &Assets::new());
        let home = page("");
        assert!(home.contains(r#"favicon.svg" type="image/svg+xml""#) && !home.contains("favicon-32"));
        // No App Store badge without a listing (Apple allows it only for a live one): the status instead.
        assert!(!home.contains("Coming soon") && !home.contains(r##"<use href="#appstore-badge"/>"##));
        assert!(home.contains("<b>In TestFlight now</b>") && !home.contains("App Store next") && home.contains("iPadOS 17 or later") && home.contains("$1 to start · $29.9 one-time unlock · iPad in TestFlight"));
        assert!(home.contains("On iPad? It’s being tested in TestFlight.") && !home.contains("testflight.apple.com"));
        // One number for the board model, from the app's catalog, on the home page and in the FAQ.
        assert_eq!(board_model_size(), "2.5 GB");
        assert!(home.contains("The board model, 2.5 GB, once") && home.contains("the default board model is 2.5 GB."));
        assert!(home.contains(r##"href="#features"><b>What it does</b>"##) && home.contains(r#"<section class="sec does-sec" id="features">"#) && !home.contains(">Features<"));
        assert!(home.contains(">Try it in your browser</a>") && home.contains("Bring it to") && home.contains("Download Alcyo."));
        for os in ["macos", "windows", "linux"] {
            assert!(home.contains(&format!(r#"<article class="dl-card" data-os="{os}" data-reveal>"#)), "a card for {os}");
        }
        assert!(home.contains("href=\"#download\"") && !home.contains("href=\"../#"));
        assert!(home.contains("$1 to try. $29.9 to keep.") && !home.contains("Free during beta") && !home.contains("class=\"facts\""));
        assert_eq!(home.matches(r#"<svg class="bfig" data-board=""#).count(), 6, "three scenes, two features and the languages' board, for the page's script to draw");
        // The languages the page names are the ones the app hears: a sentence SenseVoice writes in Hangul is read
        // again as Chinese, or left out (crates/audio), so Korean is not offered.
        let home_body = home.split_once(r#"<footer class="foot">"#).unwrap().0;
        assert!(home_body.contains(r#"id="languages""#) && home_body.contains("粵語") && !home_body.contains("한국어") && !home_body.contains("Korean"));
        assert!(!home.contains("data-relay") && !home.contains("how.js"));
        // How it works lives on its own page now, with its two figures, the result charts and the privacy matrix.
        let how = page("how");
        assert!(how.contains(r#"class="relay" data-relay"#) && how.contains(r#"class="score" data-score"#) && how.contains("../how.js"));
        assert!(how.contains(r#"class="fig-priv""#) && how.matches(r#"class="chart"#).count() >= 4);
        let compare = page("compare");
        assert!(compare.contains(r#"<table class="cmp cmp-full">"#) && compare.contains("href=\"../#download\"") && !compare.contains("Bold marks"));
        let faq = page("faq");
        assert!(faq.contains("href=\"../#download\"") && faq.contains("<details open>") && faq.contains("$29.9 one-time buyout permanently unlocks all locked features"));
        assert!(faq.contains("the default board model is a 2.5 GB download."));
        // Away from the window: the floating board, the tray, Picture in Picture and the Lock Screen, in both languages;
        // the animated SVG and the silent video are gone from the exports.
        let zh = page("zh");
        for html in [&home, &zh] {
            assert!(html.contains("TrunkApplicationStartupFailed"), "home pages reveal without waiting on WASM");
            assert!(html.contains(r#"document.querySelectorAll('[data-reveal]')"#), "inline reveal observer on home pages");
            assert!(html.contains(r#"<section class="sec away-sec" id="away">"#) && html.matches("class=\"do do-").count() == 9);
        }
        for html in [&home, &zh, &faq, &page("zh/faq")] {
            assert!(!html.contains("anim.svg") && !html.contains("Animated SVG") && !html.contains("动画 SVG"));
        }
    }

    #[test]
    fn the_app_store_badge_appears_with_a_listing() {
        let home = include_str!("../pages/home.html");
        let waiting = fill_listing(home, None, Lang::En);
        assert!(!waiting.contains("appstore-badge") && waiting.contains(r#"<ol class="steps""#) && waiting.contains("iPad in TestFlight"));
        let url = "https://apps.apple.com/app/alcyo/id0000000000";
        let listed = fill_listing(home, Some(url), Lang::En);
        assert!(listed.contains(&format!(r##"<a class="appstore" href="{url}"><svg class="badge-art""##)) && listed.contains(r##"<use href="#appstore-badge"/>"##));
        assert!(!listed.contains("TestFlight") && listed.contains("iPad on the App Store") && listed.contains(&format!(r#"<a href="{url}">Get it on the App Store.</a>"#)));
        let zh = include_str!("../pages/zh/home.html");
        let waiting = fill_listing(zh, None, Lang::Zh);
        assert!(waiting.contains("$1 下载体验 · $29.9 一次买断 · iPad 版正在 TestFlight 测试") && waiting.contains("<b>正在 TestFlight 测试</b>") && !waiting.contains("接下来上架") && !waiting.contains("appstore-badge"));
        let listed = fill_listing(zh, Some(url), Lang::Zh);
        assert!(!listed.contains("TestFlight") && listed.contains("iPad 版已上架 App Store") && listed.contains(r##"<use href="#appstore-badge"/>"##));
    }

    #[test]
    fn the_chinese_home_page_mirrors_the_english_one() {
        let zh_page = PAGES.iter().find(|p| p.slug == "zh").unwrap();
        let zh = render(zh_page, "", "", &Assets::new());
        let en = render(&PAGES[0], "", "", &Assets::new());
        assert!(zh.starts_with("<!doctype html>") && zh.contains(r#"<html lang="zh-CN">"#));
        assert!(zh.contains(r#"<meta name="description" content="Alcyo 是开会用的白板。"#) && zh.contains(r#"<meta property="og:description" content="Alcyo 是开会用的白板。"#));
        assert!(zh.contains(r#"<meta property="og:locale" content="zh_CN">"#) && en.contains(r#"<meta property="og:locale" content="en_US">"#));
        // Each names the other, both ways, and English for everyone else.
        for html in [&zh, &en] {
            assert!(html.contains(r#"<link rel="alternate" hreflang="en" href="https://alcyo.app/">"#));
            assert!(html.contains(r#"<link rel="alternate" hreflang="zh-CN" href="https://alcyo.app/zh/">"#));
            assert!(html.contains(r#"<link rel="alternate" hreflang="x-default" href="https://alcyo.app/">"#));
        }
        // A page with no translation names none.
        assert!(!render(PAGES.iter().find(|p| p.slug == "how").unwrap(), "", "", &Assets::new()).contains("hreflang=\"zh-CN\" href=\"https://alcyo.app/"));
        // The footer dropdown: the page's own language marked, the others linked; nothing sends anyone away by itself.
        assert!(en.contains(r#"href="./" lang="en" data-lang="en" aria-current="page" aria-checked="true""#));
        assert!(en.contains(r#"href="zh/" lang="zh-CN" hreflang="zh-CN" data-lang="zh-CN" aria-checked="false""#));
        assert!(en.contains(r#"href="ja/" lang="ja" hreflang="ja" data-lang="ja" aria-checked="false""#));
        assert!(zh.contains(r#"href="../" lang="en" hreflang="en" data-lang="en" aria-checked="false""#));
        assert!(zh.contains(r#"href="./" lang="zh-CN" data-lang="zh-CN" aria-current="page" aria-checked="true""#));
        assert!(zh.contains(r#"href="../zh-tw/" lang="zh-TW" hreflang="zh-TW" data-lang="zh-TW" aria-checked="false""#));
        assert!(!zh.contains("location.replace") && !zh.contains("location.href=") && !en.contains("location.replace"));
        let how = render(PAGES.iter().find(|p| p.slug == "how").unwrap(), "", "", &Assets::new());
        assert!(how.contains(r#"href="../zh/" lang="zh-CN" hreflang="zh-CN" data-lang="zh-CN" aria-checked="false""#), "an untranslated page offers the Chinese home page");
        let faq = render(PAGES.iter().find(|p| p.slug == "faq").unwrap(), "", "", &Assets::new());
        assert!(faq.contains(r#"href="../zh/faq/" lang="zh-CN" hreflang="zh-CN" data-lang="zh-CN" aria-checked="false""#), "a translated page offers its translation");
        assert!(faq.contains(r#"href="../ja/" lang="ja" hreflang="ja" data-lang="ja" aria-checked="false""#), "an untranslated FAQ offers the Japanese home page");
        let zh_faq = render(PAGES.iter().find(|p| p.slug == "zh/faq").unwrap(), "", "", &Assets::new());
        assert!(zh_faq.contains(r#"href="../../faq/" lang="en" hreflang="en" data-lang="en" aria-checked="false""#));
        assert!(zh_faq.contains(r#"href="../../ja/" lang="ja" hreflang="ja" data-lang="ja" aria-checked="false""#));
        // The approved copy, the 教研 board, and pages not yet translated marked as English.
        assert!(zh.contains(r#"<h1 class="display"><span class="l"><span>你只管说，</span></span><em class="l"><span>板书它来画。</span></em></h1>"#));
        assert!(zh.contains("<li>不用账号</li><li>听得懂中英混说</li><li>断网也能用</li>") && zh.contains("下载 macOS 版"));
        assert!(zh.contains(r#"<svg id="board" data-script="zh""#) && zh.contains("分数单元 · 教研"));
        // The opening plays on the app's two screens, the desktop's and the iPad's, in each page's language: one
        // board with its two copies, two transcripts and two clocks, and a caption that says it is drawn here.
        for (html, words) in [(&en, ["Listening", "Transcript", "Type a line for the board", "Live: one meeting, drawn in your browser"]), (&zh, ["正在收音", "转写", "输入一行，放上白板", "实时演示"])] {
            assert_eq!(html.matches("data-board-copy").count(), 2);
            assert_eq!(html.matches("data-tx").count(), 2);
            assert_eq!(html.matches("data-clock").count(), 2);
            assert_eq!(html.matches(r#"id="live-cap""#).count(), 1, "one caption, under the devices");
            assert!(html.contains(r#"<div class="fit" data-w="1180">"#) && html.contains(r#"<div class="fit" data-w="1280">"#));
            assert!(words.iter().all(|w| html.contains(w)), "the screens speak the page's language");
        }
        for (href, label) in [("../how/", "工作原理"), ("../demo/", "网页演示")] {
            assert!(zh.contains(&format!(r#"<a href="{href}" hreflang="en">{label}<small class="en-mark">（英文）</small></a>"#)), "{label} is marked as English");
        }
        assert!(zh.contains(r##"href="#download""##) && zh.contains(r##"href="#scenes""##) && zh.contains(r#"href="../field-words.bin""#) || zh.contains(r#"data-glyphs="../field-words.bin""#));
        assert_eq!(zh.matches(r#"<svg class="bfig" data-board=""#).count(), en.matches(r#"<svg class="bfig" data-board=""#).count(), "every still board, in Chinese");
        let zh_body = zh.split_once(r#"<footer class="foot">"#).unwrap().0;
        assert!(zh_body.contains("粤语") && !zh_body.contains("韩语") && !zh_body.contains("한국어"));
        // No claim of being the only or the first, and no numbers for accuracy.
        for claim in ["唯一", "第一个", "首个", "只有 Alcyo", "准确率"] {
            assert!(!zh.contains(claim), "the Chinese page says {claim}");
        }
        // The Trunk bundle, one folder down.
        assert_eq!(one_down(r#"<link href="./a.js"><script>import init from './a.js';</script>"#), r#"<link href="../a.js"><script>import init from '../a.js';</script>"#);
    }

    #[test]
    fn home_studio_controls_match_their_targets() {
        for page in PAGES.iter().filter(|p| base(p).is_empty()) {
            let html = page.content;
            let (_, features) = html.split_once(r#"id="features""#).unwrap();
            let (gallery, next) = features.split_once("</section>").unwrap();
            assert_eq!(gallery.matches("<article ").count(), 6, "{} gallery has 6 cards", page.slug);
            assert!(gallery.contains(">1 / 6</span>"), "{} gallery starts at 1 / 6", page.slug);
            let (_, studio) = next.split_once("<section ").unwrap();
            assert!(studio.contains(r#"id="paper-studio-section""#), "{} keeps paper-studio standalone", page.slug);
            for id in ["fig1", "eq2", "cite12"] {
                assert!(html.contains(&format!(r#"data-ref="{id}" aria-controls="paper-{id}""#)), "{} ref {id}", page.slug);
                assert!(html.contains(&format!(r#"id="paper-{id}" data-region="{id}""#)), "{} region {id}", page.slug);
            }
            for step in 0..4 {
                assert_eq!(html.matches(&format!(r#"aria-controls="stage-{step}""#)).count(), 2, "{} stage-{step} controls", page.slug);
                assert!(html.contains(&format!(r#"id="stage-{step}" data-step-panel="{step}""#)), "{} stage-{step} panel", page.slug);
            }
            // Interactive DOM hooks consumed by home.js.
            for hook in [
                "hero-audio", "hero-audio-btn", "clip-cap",
                "loop-pad", "loop-reply", "loop-hint",
                "paper-studio", "paper-sheet", "studio-pin-btn", "side-note-link", "pin-slot", "wb-pin-count",
                "pipe-card", "pipe-badge", "scrolly-turn", "st-step-ind",
                "cap-rail", "cap-runway", "cap-sticky", "cap-viewport", "cap-prev", "cap-next", "cap-count", "cap-progress-bar",
                "space-egg", "egg-stage", "egg-line",
            ] {
                assert!(html.contains(&format!(r#"id="{hook}""#)), "{} missing #{hook}", page.slug);
            }
            for attr in [
                r#"data-tint-btn="paper""#, r#"data-tint-btn="sepia""#, r#"data-tint-btn="dim""#,
                r#"data-margin="left""#, r#"data-margin="right""#,
                r#"data-pipe-btn="local""#, r#"data-pipe-btn="byok""#,
            ] {
                assert!(html.contains(attr), "{} missing {attr}", page.slug);
            }
        }
    }

    #[test]
    fn the_chinese_documents_are_translations_of_the_english_ones() {
        let page = |slug: &str| render(PAGES.iter().find(|p| p.slug == slug).unwrap(), "", "", &Assets::new());
        for (zh, en) in [
            ("zh/faq", "faq"),
            ("zh/privacy", "privacy"),
            ("zh/terms", "terms"),
            ("zh/compare", "compare"),
            ("zh/research", "research"),
            ("zh/blog", "blog"),
            ("zh/releases", "releases"),
            ("zh/pricing", "pricing"),
        ] {
            let html = page(zh);
            assert!(html.contains(&format!(r#"<link rel="canonical" href="https://alcyo.app/{zh}/">"#)));
            assert!(html.contains(&format!(r#"<link rel="alternate" hreflang="en" href="https://alcyo.app/{en}/">"#)) && html.contains(&format!(r#"<link rel="alternate" hreflang="zh-CN" href="https://alcyo.app/{zh}/">"#)));
            assert!(page(en).contains(&format!(r#"<link rel="alternate" hreflang="zh-CN" href="https://alcyo.app/{zh}/">"#)), "{en} names its translation");
            assert!(html.contains(r#"href="../../site.css"#) && html.contains(r##"<a class="btn dark sm" href="../#download">"##), "{zh} sits two folders down");
            assert!(!html.contains("只有 Alcyo"), "{zh} says only Alcyo");
        }
        for (zh, en) in [("zh/research", "research"), ("zh/blog", "blog"), ("zh/releases", "releases"), ("zh/pricing", "pricing")] {
            assert_eq!(page(zh).matches("<section ").count(), page(en).matches("<section ").count(), "{zh} matches section count of {en}");
            assert!(page(zh).contains("pages.css") && page(en).contains("pages.css"));
            assert!(page(zh).contains(r#"<p class="updated">"#) && page(en).contains(r#"<p class="updated">"#));
        }
        assert_eq!(page("zh/pricing").matches("<tr").count(), page("pricing").matches("<tr").count());
        assert_eq!(page("zh/pricing").matches("<details").count(), page("pricing").matches("<details").count());
        for slug in ["pricing", "zh/pricing"] {
            let html = page(slug);
            assert!(html.contains("$1") && html.contains("$29.9"), "{slug} shows both tiers");
        }
        // The legal pages say that the English one governs, at the top, and link it.
        for (zh, en) in [("zh/privacy", "privacy"), ("zh/terms", "terms")] {
            let html = page(zh);
            let note = format!(r#"<p class="tr-note">本页为译文，如与英文版有出入，以英文版为准。<a href="../../{en}/" hreflang="en" lang="en">English</a></p>"#);
            assert!(html.contains(&note), "{zh} says the English governs");
            assert!(html.find(&note) < html.find("<aside>"));
        }
        // Closed-source commercial scrub: no internal stack/crate/model leaks or banned copy across public pages.
        for p in &PAGES {
            if p.slug == "how" {
                continue;
            }
            let rendered = render(p, "", "", &Assets::new());
            for leak in [
                "crates.io/crates/", "RUST + GPUI", "alcyo-site-gen",
                "Zathura", "zathura", "Zotero", "MarginNote", "LiquidText",
                "FIG. 0", "draft-ticks", "08 / Download",
                "你们的会，留在这间屋里", "免费使用，规则清楚",
            ] {
                assert!(!rendered.contains(leak), "leak found on {}: {leak}", p.slug);
            }
            for tech in ["GPUI", "GBNF", "llama.cpp", "sherpa-onnx", "Qwen3-4B"] {
                assert!(!rendered.contains(tech), "internal tech found on {}: {tech}", p.slug);
            }
        }
        // The terms show proprietary notice and matching web font & demo media rows in EN and ZH.
        let (en_t, zh_t) = (page("terms"), page("zh/terms"));
        assert!(en_t.contains("Third-Party Notices") && zh_t.contains("Third-Party Notices"));
        assert_eq!(zh_t.matches("<tr>").count(), en_t.matches("<tr>").count());
        assert_eq!(page("zh/compare").matches("<tr").count(), page("compare").matches("<tr").count());
        assert_eq!(page("zh/faq").matches("<details").count(), page("faq").matches("<details").count());
        assert!(page("zh/faq").contains("2.5 GB") && page("zh/privacy").contains("保存会议录音"));
    }

    #[test]
    fn the_chinese_fonts_hold_every_character_of_the_headlines() {
        // scripts/site-zh-fonts.py writes the subsets and this list; a headline with a character outside it falls
        // back to a system font, so run the script again.
        let list = include_str!("../zh-fonts.txt");
        let set = |key: &str| list.lines().find_map(|l| l.strip_prefix(key)).unwrap_or_default().to_owned();
        let (song, kai) = (set("song "), set("kai "));
        let cjk = |c: &char| matches!(*c as u32, 0x3000..=0x303F | 0x3400..=0x9FFF | 0xFF00..=0xFFEF);
        for page in PAGES.iter().filter(|p| p.lang == Lang::Zh) {
            let mut rest = page.content;
            while let Some(start) = rest.find(r#"class="display">"#) {
                let heading = &rest[start..rest[start..].find("</h").map_or(rest.len(), |i| start + i)];
                let (plain, red) = heading.split_once("<em>").unwrap_or((heading, ""));
                for c in plain.chars().filter(cjk) {
                    assert!(song.contains(c), "{c} in a headline of {} is not in the Song subset", page.slug);
                }
                for c in red.chars().filter(cjk) {
                    assert!(kai.contains(c), "{c} in a red line of {} is not in the Kai subset", page.slug);
                }
                rest = &rest[start + 1..];
            }
            let red_lines = page.content.split(r#"<p class="claim"#).skip(1)
                .chain(page.content.split(r#"<p class="ht-oath">"#).skip(1))
                .chain(page.content.split(r#"<div class="cmp-cta">"#).skip(1));
            for line in red_lines {
                for c in line[..line.find("</p>").unwrap_or(line.len())].chars().filter(cjk) {
                    assert!(kai.contains(c), "{c} in a red line of {} is not in the Kai subset", page.slug);
                }
            }
        }
    }

    #[test]
    fn trunk_assets_and_reload_script_survive_rendering() {
        let bundle = r#"<!doctype html><html><head><link rel="stylesheet" href="./style-hash.css" integrity="sha384-test"><script type="module">import './demo-hash.js';</script></head><body><script>window.reloadTest = true;</script></body></html>"#;
        for page in PAGES.iter().filter(|p| matches!(base(p), "" | "demo")) {
            let html = render(
                page,
                contents(bundle, "head").unwrap(),
                contents(bundle, "body").unwrap(),
                &Assets::new(),
            );
            assert!(html.contains(contents(bundle, "head").unwrap()));
            assert!(html.contains(contents(bundle, "body").unwrap()));
            assert_eq!(html.matches("<head>").count(), 1);
            assert_eq!(html.matches("<body").count(), 1);
        }
        assert!(contents("<head>unfinished", "head").is_err());
    }

    #[test]
    fn download_sizes_come_from_the_release_packages() {
        let release = serde_json::json!({ "assets": [
            { "name": "alcyo-0.27.0-arm64-macos.zip", "size": 845_000_000u64 },
            { "name": "alcyo-0.27.0-x86_64-macos.zip", "size": 847_000_000u64 },
            { "name": "alcyo-0.27.0-x86_64-macos-none.zip", "size": 70_000_000u64 },
            { "name": "alcyo-0.27.0-x86_64-linux.tar.gz", "size": 876_246_171u64 },
            { "name": "alcyo-0.27.0-x86_64-linux-en.tar.gz", "size": 1_200_000_000u64 },
            { "name": "manifest.json", "size": 900u64 },
        ]});
        let assets = parse_assets(&release);
        assert_eq!(package_size(&assets, "macos"), Some(847_000_000));
        assert_eq!(package_size(&assets, "macos-none"), Some(70_000_000));
        let with_dmg: Assets = vec![("alcyo-0.34.0-arm64-macos.zip".into(), 845_000_000), ("alcyo-0.34.0-arm64-macos.dmg".into(), 830_000_000)];
        assert_eq!(package_size(&with_dmg, "macos"), Some(830_000_000), "the disk image is what the page offers");
        assert_eq!(package_size(&assets, "linux"), Some(876_246_171));
        assert_eq!(package_size(&assets, "windows"), None);
        assert_eq!(human_size(876_246_171), "836 MB");
        assert_eq!(human_size(1_200_000_000), "1.1 GB");
        assert_eq!(
            fill_sizes("<em>{{ size:linux }}</em><em>{{ size:windows-ja }}</em>", &assets),
            "<em>836 MB</em><em></em>"
        );
        let home = render(&PAGES[0], "", "", &assets);
        assert!(home.contains("<small>808 MB</small>") && !home.contains("{{ size:"));
    }

    #[test]
    fn motion_markup_is_written_at_build_time() {
        assert_eq!(
            headline_lines(r#"<h2 class="display" data-x><span>One,</span><em>two.</em></h2><span>left</span>"#),
            r#"<h2 class="display" data-x><span class="l"><span>One,</span></span><em class="l"><span>two.</span></em></h2><span>left</span>"#
        );
        let home = render(&PAGES[0], "", "", &Assets::new());
        assert!(home.contains(r#"<h1 class="display"><span class="l"><span>You talk.</span></span><em class="l"><span>It draws the meeting.</span></em></h1>"#));
    }

    #[test]
    fn metadata_is_escaped_for_html_attributes() {
        assert_eq!(
            escape("A & B <\"board\">"),
            "A &amp; B &lt;&quot;board&quot;&gt;"
        );
    }

    #[test]
    fn not_found_pages_and_logo_loader_are_rendered() {
        let home = render(&PAGES[0], "", "", &Assets::new());
        let zh_home = render(PAGES.iter().find(|p| p.slug == "zh").unwrap(), "", "", &Assets::new());
        for html in [&home, &zh_home] {
            assert!(html.contains(r#"id="page-loader""#) && html.contains(r#"class="pl-stroke""#));
            assert!(html.contains("M5 21c3-9 6-14 9-14s4 6 1 10-8 3-6-1 8-4 14 1"));
            assert!(html.contains(r#"<noscript><style>.page-loader{display:none!important}</style></noscript>"#));
        }
        for lang in Lang::ALL {
            let nf = render_not_found(lang, &Assets::new());
            let header = nf.split_once("</header>").expect("404 header").0;
            let footer = nf.split_once(r#"<footer class="foot">"#).expect("404 footer").1;
            assert!(!header.contains("lang-picker") && !header.contains("lang-sw") && !header.contains("drawer-lang"), "{lang:?} 404 nav clean");
            assert!(footer.contains("data-lang-picker") && footer.matches(r#"class="lang-opt""#).count() == Lang::ALL.len(), "{lang:?} 404 footer picker");
            assert!(nf.contains(r#"id="page-loader""#) && nf.contains(r#"id="nf-path""#) && nf.contains(r#"id="nf-redraw""#));
            assert!(nf.contains(r#"<meta name="robots" content="noindex">"#));
            let lower = nf.to_ascii_lowercase();
            for bad in ["#fafafa", "#0d0d0f", "#f4f4f6", "zotero", "zathura", "marginnote", "liquidtext", "rust + gpui", "location.replace"] {
                assert!(!lower.contains(bad), "unexpected token in {lang:?} 404: {bad}");
            }
        }
        let nf_en = render_not_found(Lang::En, &Assets::new());
        let nf_zh = render_not_found(Lang::Zh, &Assets::new());
        assert!(nf_en.contains(r#"href="/site.css?v="#) && nf_en.contains(r#"href="/404.html" lang="en" data-lang="en" aria-current="page""#));
        assert!(nf_zh.contains(r#"href="/zh.css?v="#) && nf_zh.contains(r#"你要见的，"#) && nf_zh.contains(r#"不在这块白板里。"#));
        assert!(render_not_found(Lang::Ja, &Assets::new()).contains(r#"href="/ja/404.html" lang="ja" data-lang="ja" aria-current="page""#));
        let fonts: std::collections::HashMap<&str, std::collections::HashSet<char>> = include_str!("../zh-fonts.txt")
            .lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(k, v)| (k, v.chars().collect()))
            .collect();
        for ch in "你要见的，".chars() {
            assert!(fonts["song"].contains(&ch), "missing song glyph: {ch}");
        }
        for ch in "不在这块白板里。".chars() {
            assert!(fonts["kai"].contains(&ch), "missing kai glyph: {ch}");
        }
    }
}
