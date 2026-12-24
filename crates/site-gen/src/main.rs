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

/// The languages the site is written in. English is the original; a page in Chinese lives under `zh/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    En,
    Zh,
}

impl Lang {
    /// The page's `lang`, and its `hreflang` where another page names it.
    fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh-CN",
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

const PAGES: [Page; 14] = [
    Page {
        slug: "",
        lang: Lang::En,
        title: "Alcyo · you talk, it draws",
        description: "Alcyo is the whiteboard for meetings. It listens and draws the meeting as you talk: titles, boxes, arrows and to-dos, handwritten on a board, on your own computer. No account, no bot in the call. Free to download.",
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
        description: "Alcyo 是开会用的白板。边听边画，将会议脉络手绘在白板上，全部在本机完成。免注册、无机器人进会，当前版本免费。",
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
];

/// The Rust crates the terms list, written into the English page by scripts/site-licenses.py and shown as they are
/// on the translation.
fn crates_list() -> &'static str {
    let terms = include_str!("../pages/terms.html");
    let start = terms.find("<!-- crates -->").expect("the terms list the crates");
    let end = terms.find("<!-- /crates -->").expect("the crates' list ends") + "<!-- /crates -->".len();
    &terms[start..end]
}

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
    match page.slug {
        "zh" => "",
        slug => slug.strip_prefix("zh/").unwrap_or(slug),
    }
}

/// The same page in the other language, once it is written.
fn counterpart(page: &Page) -> Option<&'static Page> {
    PAGES.iter().find(|p| p.lang != page.lang && base(p) == base(page))
}

/// The documents: a headline, a summary beside the text with the date it was last updated, and pages.css.
fn is_document(page: &Page) -> bool {
    matches!(base(page), "faq" | "privacy" | "terms" | "guide")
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
    let home_depth = usize::from(page.lang == Lang::Zh);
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

/// EN / 中文 at the right of the navigation: the page's language marked, the other a link to the same page in it,
/// or to that language's home page while the page is not translated. It never sends anyone anywhere by itself; the
/// page's script only marks the browser's language when it is the other one.
fn lang_switch(page: &Page) -> String {
    let other_home = PAGES.iter().find(|p| p.lang != page.lang && base(p).is_empty()).expect("a home page in each language");
    let other = link(page, counterpart(page).unwrap_or(other_home));
    let item = |lang: Lang, label: &str| {
        if lang == page.lang {
            format!(r#"<a href="./" lang="{code}" data-lang="{code}" aria-current="page">{label}</a>"#, code = lang.code())
        } else {
            format!(r#"<a href="{other}" lang="{code}" hreflang="{code}" data-lang="{code}">{label}</a>"#, code = lang.code())
        }
    };
    format!(r#"<span class="lang-sw" role="group" aria-label="Language · 语言">{}{}</span>"#, item(Lang::En, "EN"), item(Lang::Zh, "中文"))
}

/// The iPad section's call: Apple's badge, linked, once there is a listing; until then, an honest status.
fn app_store_badge(listing: Option<&str>, lang: Lang) -> String {
    if lang == Lang::Zh {
        return match listing {
            Some(url) => {
                let badge = r##"<svg class="badge-art" viewBox="0 0 119.66407 40" role="img" aria-label="在 App Store 下载"><use href="#appstore-badge"/></svg>"##;
                format!(r#"<div class="ipad-get"><a class="appstore" href="{url}">{badge}</a><span class="ipad-req">需要 iPadOS 17 或更高版本</span></div>"#)
            }
            None => r##"<div class="ipad-status"><span class="sq"><svg class="ic"><use href="#i-ipad"/></svg></span><span><b>正在 TestFlight 测试</b><span>需要 iPadOS 17 或更高版本</span></span></div>
        <ol class="steps" aria-label="iPad 版开发进度"><li class="done"><svg class="ic"><use href="#i-check"/></svg>开发完成</li><li class="now" aria-current="step">TestFlight</li><li>App Store</li></ol>
        <a class="tf-req mono" href="mailto:support@alcyo.app?subject=Alcyo%20iPad%20TestFlight">申请 TestFlight 资格 →</a>"##
                .to_owned(),
        };
    }
    match listing {
        Some(url) => {
            let badge = r##"<svg class="badge-art" viewBox="0 0 119.66407 40" role="img" aria-label="Download on the App Store"><use href="#appstore-badge"/></svg>"##;
            format!(r#"<div class="ipad-get"><a class="appstore" href="{url}">{badge}</a><span class="ipad-req">iPadOS 17 or later</span></div>"#)
        }
        None => r##"<div class="ipad-status"><span class="sq"><svg class="ic"><use href="#i-ipad"/></svg></span><span><b>In TestFlight now</b><span>iPadOS 17 or later</span></span></div>
        <ol class="steps" aria-label="Where the iPad app is"><li class="done"><svg class="ic"><use href="#i-check"/></svg>Built</li><li class="now" aria-current="step">TestFlight</li><li>App Store</li></ol>
        <a class="tf-req mono" href="mailto:support@alcyo.app?subject=Alcyo%20iPad%20TestFlight">Request TestFlight access →</a>"##
            .to_owned(),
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
    out = out.replace("{{ crates }}", crates_list()).replace("{{ version }}", env!("CARGO_PKG_VERSION"));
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
    let updated = match page.lang {
        Lang::En => format!("Updated {UPDATED}"),
        Lang::Zh => format!("更新于 {UPDATED}"),
    };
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
    // The same page in the other language, both ways, with English for everyone else.
    let alternates = counterpart(page).map_or_else(String::new, |other| {
        let (en, zh) = if page.lang == Lang::En { (url.clone(), canonical(other)) } else { (canonical(other), url.clone()) };
        format!(
            r#"
  <link rel="alternate" hreflang="en" href="{en}">
  <link rel="alternate" hreflang="zh-CN" href="{zh}">
  <link rel="alternate" hreflang="x-default" href="{en}">"#
        )
    });
    let (locale, image_alt) = match page.lang {
        Lang::En => ("en_US", "Alcyo: can a whiteboard keep up with a meeting? Words in many languages written in stroke order."),
        Lang::Zh => ("zh_CN", "Alcyo：白板跟得上开会吗？多种语言的词，按笔顺写出来。"),
    };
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
    let nav_script = r#"<script>(function(){var n=document.getElementById('nav'),ib=document.getElementById('ink-bar'),f=function(){n.classList.toggle('solid',scrollY>24);if(ib){var h=Math.max(1,document.documentElement.scrollHeight-innerHeight);ib.style.transform='scaleX('+Math.min(1,Math.max(0,scrollY/h)).toFixed(4)+')'}};f();addEventListener('scroll',f,{passive:true});addEventListener('resize',f,{passive:true});var b=document.getElementById('nav-menu-btn'),d=document.getElementById('nav-drawer');if(b&&d){var c=function(o){n.classList.toggle('open',o);b.setAttribute('aria-expanded',String(o))};b.addEventListener('click',function(){c(!n.classList.contains('open'))});d.querySelectorAll('a').forEach(function(a){a.addEventListener('click',function(){c(false)})});addEventListener('keydown',function(e){if(e.key==='Escape')c(false)})}})()</script>"#;
    let reveal_script = if base(page).is_empty() {
        r##"
<script>(function(){var zh=document.documentElement.lang.startsWith('zh'),r=document.querySelectorAll('[data-reveal]'),all=function(){r.forEach(function(e){e.classList.add('in')})};if(document.documentElement.classList.contains('still')||matchMedia('(prefers-reduced-motion:reduce)').matches||!('IntersectionObserver' in window)){all()}else{var io=new IntersectionObserver(function(es){es.forEach(function(x){if(x.isIntersecting){x.target.classList.add('in');io.unobserve(x.target)}})},{rootMargin:'0px 0px -4% 0px'});r.forEach(function(e){if(e.getBoundingClientRect().top<innerHeight)e.classList.add('in');else io.observe(e)});addEventListener('TrunkApplicationStartupFailed',all)}document.querySelectorAll('.ipad img').forEach(function(i){var s=function(){i.classList.add('ld')};if(i.complete&&i.naturalWidth>0)s();else{i.addEventListener('load',s,{once:true});i.addEventListener('error',s,{once:true})}});var ic=document.querySelector('.ipad-card');if(ic){var mb=ic.querySelectorAll('.ipad-mode button');mb.forEach(function(btn){btn.addEventListener('click',function(){var dark=btn.getAttribute('data-mode')==='dark';ic.classList.toggle('is-dark',dark);mb.forEach(function(o){o.setAttribute('aria-pressed',String(o===btn))})})})}var ab=document.getElementById('hero-audio-btn'),au=document.getElementById('hero-audio');if(ab&&au){var tx=ab.querySelector('.ab-tx'),tm=ab.querySelector('.ab-tm'),bars=ab.querySelectorAll('.ab-eq i'),binsIdx=[2,5,9,14,20],ac=null,an=null,bins=null,eqRaf=0,fmt=function(s){s=Math.floor(s||0);return Math.floor(s/60)+':'+String(s%60).padStart(2,'0')},stopEq=function(){if(eqRaf){cancelAnimationFrame(eqRaf);eqRaf=0}bars.forEach(function(i){i.style.setProperty('--lv','.24')})},tickEq=function(){if(au.paused||!an){stopEq();return}an.getByteFrequencyData(bins);for(var i=0;i<bars.length;i++){var v=(bins[binsIdx[i]]||0)/255;bars[i].style.setProperty('--lv',(0.22+v*0.78).toFixed(3))}eqRaf=requestAnimationFrame(tickEq)},ensureEq=function(){if(an||ab.hasAttribute('data-fallback'))return;try{var AC=window.AudioContext||window.webkitAudioContext;if(!AC)throw 0;ac=new AC();var src=ac.createMediaElementSource(au);an=ac.createAnalyser();an.fftSize=64;an.smoothingTimeConstant=0.72;src.connect(an);an.connect(ac.destination);bins=new Uint8Array(an.frequencyBinCount)}catch(e){ab.setAttribute('data-fallback','1')}},set=function(p){ab.classList.toggle('playing',p);ab.setAttribute('aria-pressed',String(p));if(tx)tx.textContent=tx.getAttribute(p?'data-pause':'data-play');if(p){if(ac&&ac.state==='suspended')ac.resume().catch(function(){});if(an){cancelAnimationFrame(eqRaf);eqRaf=requestAnimationFrame(tickEq)}}else{stopEq()}};ab.addEventListener('click',function(){if(au.paused){ensureEq();au.play().then(function(){set(true)}).catch(function(){set(false)})}else{au.pause();set(false)}});au.addEventListener('timeupdate',function(){if(tm)tm.textContent=fmt(au.currentTime)});au.addEventListener('ended',function(){au.currentTime=0;set(false);if(tm)tm.textContent='0:00'})}var lp=document.getElementById('loop-pad'),lr=document.getElementById('loop-reply'),lh=document.getElementById('loop-hint');if(lp&&lr){var lpath=lp.querySelector('.user-loop'),drawing=false,pts=[],pt=function(e){var rc=lp.getBoundingClientRect();return[(e.clientX-rc.left)*400/Math.max(1,rc.width),(e.clientY-rc.top)*240/Math.max(1,rc.height)]},setD=function(ps){if(!lpath)return;if(!ps.length){lpath.setAttribute('d','');return}var d='M'+ps[0][0].toFixed(1)+' '+ps[0][1].toFixed(1);for(var i=1;i<ps.length;i++)d+=' L'+ps[i][0].toFixed(1)+' '+ps[i][1].toFixed(1);lpath.setAttribute('d',d)},finish=function(){if(!drawing)return;drawing=false;if(pts.length<2){setD([]);lr.classList.remove('show');if(lh)lh.textContent=lh.getAttribute('data-idle');return}var minX=1e9,maxX=-1e9,minY=1e9,maxY=-1e9;pts.forEach(function(p){if(p[0]<minX)minX=p[0];if(p[0]>maxX)maxX=p[0];if(p[1]<minY)minY=p[1];if(p[1]>maxY)maxY=p[1]});var w=maxX-minX,h=maxY-minY,cx=(minX+maxX)/2;if(Math.max(w,h)<18){setD([]);lr.classList.remove('show');if(lh)lh.textContent=lh.getAttribute('data-idle');return}var msg;if(minX<155&&maxX>245){msg=zh?'↔ 已将「内测」与「发布」连线':'↔ Beta + Launch linked'}else if(cx<195){msg=zh?'✓ 已锁定「内测」· 11 月 20 日':'✓ Beta locked · Nov 20'}else{msg=zh?'★ 已标星「发布」为重点':'★ Launch starred as priority'}lr.textContent=msg;lr.classList.add('show');if(lh)lh.textContent=lh.getAttribute('data-done')};lp.addEventListener('pointerdown',function(e){if(e.button&&e.button!==0)return;e.preventDefault();drawing=true;pts=[pt(e)];setD(pts);lr.classList.remove('show');if(lp.setPointerCapture)try{lp.setPointerCapture(e.pointerId)}catch(err){}});lp.addEventListener('pointermove',function(e){if(!drawing)return;var p=pt(e),last=pts[pts.length-1];if(Math.hypot(p[0]-last[0],p[1]-last[1])>2.5){pts.push(p);setD(pts)}});lp.addEventListener('pointerup',finish);lp.addEventListener('pointercancel',finish)}var sk=document.getElementById('space-egg'),es=document.getElementById('egg-stage'),el=document.getElementById('egg-line'),fin=document.querySelector('.final');if(sk&&es&&el){var lines=zh?['★ 周五前发布 v1.0','□ 林芳负责发布说明','内测 → 反馈 → 正式发布']:['★ Ship v1.0 this Friday','□ Ana takes the launch post','Beta → Feedback → Launch'],ei=0,et=0,pt2=0,fireEgg=function(){el.textContent=lines[ei%lines.length];ei++;sk.classList.add('pressed');clearTimeout(pt2);pt2=setTimeout(function(){sk.classList.remove('pressed')},180);es.classList.add('on');es.setAttribute('aria-hidden','false');clearTimeout(et);et=setTimeout(function(){es.classList.remove('on');es.setAttribute('aria-hidden','true')},4500)};sk.addEventListener('click',fireEgg);es.addEventListener('click',function(){clearTimeout(et);es.classList.remove('on');es.setAttribute('aria-hidden','true')});addEventListener('keydown',function(e){if(e.key==='Escape'&&es.classList.contains('on')){clearTimeout(et);es.classList.remove('on');es.setAttribute('aria-hidden','true');return}if(e.code!=='Space'||e.ctrlKey||e.metaKey||e.altKey||e.shiftKey)return;var a=document.activeElement;if(a&&(/^(INPUT|TEXTAREA|SELECT|BUTTON|A|DETAILS|SUMMARY)$/.test(a.tagName)||a.isContentEditable))return;if(!fin)return;var rc=fin.getBoundingClientRect();if(rc.top<innerHeight&&rc.bottom>80){e.preventDefault();fireEgg()}})}var ecoBtns=document.querySelectorAll('.eco-tabs button[data-eco]'),ecoCards=document.querySelectorAll('.eco-card[data-cat]');if(ecoBtns.length&&ecoCards.length){ecoBtns.forEach(function(btn){btn.addEventListener('click',function(){var cat=btn.getAttribute('data-eco');ecoBtns.forEach(function(o){o.setAttribute('aria-pressed',String(o===btn))});ecoCards.forEach(function(card){card.classList.toggle('is-hidden',cat!=='all'&&card.getAttribute('data-cat')!==cat)})})})}var ps=document.getElementById('paper-studio');if(ps){var tBtns=ps.querySelectorAll('[data-tint-btn]'),rChips=ps.querySelectorAll('.xref-chip[data-ref]'),regions=ps.querySelectorAll('.paper-region[data-region]'),st=document.getElementById('studio-status'),pinBtn=document.getElementById('studio-pin-btn'),pinCnt=document.getElementById('wb-pin-count'),snLink=document.getElementById('side-note-link'),stText=zh?{cite12:'已高亮 [12] · 本地 Qwen3-4B GBNF 语法解码',fig1:'已高亮 Fig. 1 · 单句落笔延迟预算',eq2:'已高亮 Eq. (2) · 受约束解码目标函数'}:{cite12:'Citation [12] highlighted · Local Qwen3-4B GBNF runtime',fig1:'Fig. 1 highlighted · Sentence-to-stroke latency budget',eq2:'Eq. (2) highlighted · Constrained grammar decoding loss'},pickRef=function(id){rChips.forEach(function(c){c.classList.toggle('is-active',c.getAttribute('data-ref')===id)});regions.forEach(function(rg){rg.classList.toggle('is-hot',rg.getAttribute('data-region')===id)});if(st&&stText[id]){var sp=st.querySelector('span');if(sp)sp.textContent=stText[id]}};tBtns.forEach(function(b){b.addEventListener('click',function(){var t=b.getAttribute('data-tint-btn');ps.setAttribute('data-tint',t);tBtns.forEach(function(o){o.setAttribute('aria-pressed',String(o===b))})})});rChips.forEach(function(c){c.addEventListener('click',function(){pickRef(c.getAttribute('data-ref'))})});if(snLink){snLink.addEventListener('click',function(){pickRef('fig1')})}pickRef('fig1');if(pinBtn){var pCard=ps.querySelector('.pinned-card');pinBtn.addEventListener('click',function(){var pinned=ps.classList.toggle('is-pinned');pinBtn.setAttribute('aria-pressed',String(pinned));if(pCard)pCard.setAttribute('aria-hidden',String(!pinned));var sp=pinBtn.querySelector('span');if(sp)sp.textContent=sp.getAttribute(pinned?'data-done':'data-idle');if(pinCnt)pinCnt.textContent=zh?(pinned?'已钉 1 张':'已钉 0 张'):(pinned?'1 pinned':'0 pinned')})}}var pc=document.getElementById('pipe-card');if(pc){var pBtns=pc.querySelectorAll('[data-pipe-btn]'),pBadge=document.getElementById('pipe-badge'),pmTitle=document.getElementById('pf-model-title'),pmSub=document.getElementById('pf-model-sub'),pmPath=document.getElementById('pm-path'),pmGuard=document.getElementById('pm-guard'),pmPayload=document.getElementById('pm-payload'),pMode={local:zh?{b:'0 B 上传',t:'Qwen3-4B (GBNF)',s:'Metal / Vulkan / CPU · 本机',p:'无（仅本机回环）',g:'GBNF 语法锁',d:'仅留存内存'}:{b:'0 B uploaded',t:'Qwen3-4B (GBNF)',s:'Metal / Vulkan / CPU · local',p:'None (loopback only)',g:'GBNF grammar lock',d:'In-memory only'},byok:zh?{b:'加密直连你的 API Key',t:'自有 BYOK 模型',s:'仅传文本 · 不传录音',p:'TLS 1.3 直连所选服务商',g:'结构化 JSON 校验',d:'仅转写文本与板书'}:{b:'Encrypted direct request to your key',t:'Your BYOK Model',s:'Text only · no audio',p:'Direct HTTPS (TLS 1.3)',g:'Structured JSON schema',d:'Transcript text only'}};pBtns.forEach(function(b){b.addEventListener('click',function(){var m=b.getAttribute('data-pipe-btn'),cfg=pMode[m]||pMode.local;pc.setAttribute('data-mode',m);pBtns.forEach(function(o){o.setAttribute('aria-pressed',String(o===b))});if(pBadge){var bs=pBadge.querySelector('span');if(bs)bs.textContent=cfg.b}if(pmTitle)pmTitle.textContent=cfg.t;if(pmSub)pmSub.textContent=cfg.s;if(pmPath)pmPath.textContent=cfg.p;if(pmGuard)pmGuard.textContent=cfg.g;if(pmPayload)pmPayload.textContent=cfg.d})})}var sc=document.getElementById('scrolly-turn');if(sc){var sBtns=sc.querySelectorAll('[data-step-btn]'),sPanels=sc.querySelectorAll('[data-step-panel]'),sDots=sc.querySelectorAll('[data-step-dot]'),sInd=document.getElementById('st-step-ind'),setStep=function(i){var idx=Math.max(0,Math.min(3,Number(i)||0));sc.setAttribute('data-step',String(idx));sBtns.forEach(function(b){var on=Number(b.getAttribute('data-step-btn'))===idx;b.classList.toggle('is-active',on);b.setAttribute('aria-selected',String(on))});sPanels.forEach(function(p){var on=Number(p.getAttribute('data-step-panel'))===idx;p.classList.toggle('is-active',on);p.setAttribute('aria-hidden',String(!on))});sDots.forEach(function(d){d.classList.toggle('is-active',Number(d.getAttribute('data-step-dot'))===idx)});if(sInd)sInd.textContent='0'+(idx+1)+' / 04'};sBtns.forEach(function(b){b.addEventListener('click',function(){setStep(b.getAttribute('data-step-btn'))})});if('IntersectionObserver' in window){var sio=new IntersectionObserver(function(es){es.forEach(function(x){if(x.isIntersecting)setStep(x.target.getAttribute('data-step-btn'))})},{rootMargin:'-36% 0px -46% 0px'});sBtns.forEach(function(b){sio.observe(b)})}}var rail=document.getElementById('cap-rail'),runway=document.getElementById('cap-runway'),sticky=document.getElementById('cap-sticky'),vp=document.getElementById('cap-viewport');if(rail&&runway&&sticky&&vp){var rPrev=document.getElementById('cap-prev'),rNext=document.getElementById('cap-next'),rCnt=document.getElementById('cap-count'),rBar=document.getElementById('cap-progress-bar'),rCards=Array.prototype.slice.call(rail.children),rN=rCards.length,rm=matchMedia('(prefers-reduced-motion:reduce)').matches,isDesk=function(){return innerWidth>=900&&!rm&&!document.documentElement.classList.contains('still')},maxTx=0,curIdx=0,raf=0,updateUI=function(tx,mx){var p=mx>0?Math.min(1,Math.max(0,tx/mx)):0,best=0,bestD=1e9;rCards.forEach(function(c,i){var d=Math.abs(c.offsetLeft-tx);if(d<bestD){bestD=d;best=i}});if(mx>0&&tx>=mx-8)best=rN-1;curIdx=best;rCards.forEach(function(c,i){c.classList.toggle('is-active',i===best)});if(rCnt)rCnt.textContent='0'+(best+1)+' / 0'+rN;if(rBar)rBar.style.transform='scaleX('+Math.max(1/Math.max(1,rN),p).toFixed(3)+')';if(rPrev)rPrev.disabled=tx<=4;if(rNext)rNext.disabled=tx>=mx-4},drawScroll=function(){raf=0;if(!isDesk()){rail.style.transform='';var mx=Math.max(0,vp.scrollWidth-vp.clientWidth);updateUI(vp.scrollLeft,mx);return}var rc=runway.getBoundingClientRect(),tx=Math.min(maxTx,Math.max(0,-rc.top));rail.style.transform='translate3d('+(-tx.toFixed(2))+'px,0,0)';updateUI(tx,maxTx)},reqDraw=function(){if(!raf)raf=requestAnimationFrame(drawScroll)},measure=function(){if(!isDesk()){runway.style.height='';rail.style.transform='';maxTx=0;drawScroll();return}var padL=parseFloat(getComputedStyle(vp).paddingLeft)||0;maxTx=Math.max(0,rail.scrollWidth-(vp.clientWidth-padL));runway.style.height=Math.ceil(sticky.offsetHeight+maxTx)+'px';drawScroll()},goCard=function(dir){var target=Math.min(rN-1,Math.max(0,curIdx+dir));if(!isDesk()){var step=rCards[0]?rCards[0].getBoundingClientRect().width+14:320;vp.scrollBy({left:dir*step,behavior:rm?'auto':'smooth'});return}var runTop=window.scrollY+runway.getBoundingClientRect().top,off=Math.min(maxTx,Math.max(0,rCards[target].offsetLeft));window.scrollTo({top:runTop+off,behavior:'smooth'})};if(rPrev)rPrev.addEventListener('click',function(){goCard(-1)});if(rNext)rNext.addEventListener('click',function(){goCard(1)});addEventListener('scroll',reqDraw,{passive:true});addEventListener('resize',measure,{passive:true});vp.addEventListener('scroll',reqDraw,{passive:true});addEventListener('load',measure,{once:true});if('ResizeObserver' in window){var ro=new ResizeObserver(measure);ro.observe(rail);ro.observe(vp)}measure()}if('IntersectionObserver' in window){var navLinks=document.querySelectorAll('header.nav .links a[href*="#"]'),railLinks=document.querySelectorAll('#desk-rail a[data-rail]'),secs=['scenes','languages','features','away','local','ecosystem','compare','download'].map(function(id){return document.getElementById(id)}).filter(Boolean);if((navLinks.length||railLinks.length)&&secs.length){var spy=new IntersectionObserver(function(es){es.forEach(function(x){if(x.isIntersecting){var id=x.target.id;navLinks.forEach(function(a){a.classList.toggle('cur',a.getAttribute('href').endsWith('#'+id))});railLinks.forEach(function(a){a.classList.toggle('is-active',a.getAttribute('data-rail')===id)})}})},{rootMargin:'-28% 0px -60% 0px'});secs.forEach(function(s){spy.observe(s)})}}})()</script>"##
    } else {
        ""
    };
    let css_version = version(SITE_CSS);
    let content = headline_lines(&dated(page, fill(page, page.content, assets)));
    format!(
        r##"<!doctype html>
<!-- Generated by alcyo-site-gen; edit crates/site-gen/pages and its shared Rust layout. -->
<html lang="{lang}">
<head>
  <meta charset="UTF-8">
  <script>(function(c){{c.add('js');if(/[?&]t=/.test(location.search))c.add('still')}})(document.documentElement.classList)</script>
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <title>{title}</title>
  <meta name="description" content="{description}">
  {social}
  <meta name="theme-color" content="#f5f3ee">
  <link rel="icon" href="{prefix}favicon.ico" sizes="48x48">
  <link rel="icon" href="{prefix}favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="{prefix}apple-touch-icon.png">
  {preload}
  <link rel="stylesheet" href="{prefix}site.css?v={css_version}">
  {document_style}
  {bundled_head}
</head>
<body class="page-{kind}">
<div class="ink-bar" id="ink-bar" aria-hidden="true"></div>
{SPRITE}
{nav}
{content}
{footer}
{nav_script}{reveal_script}
{bundled_body}
</body>
</html>
"##,
        title = escape(page.title),
        description = escape(page.description),
        social = social(page),
        lang = page.lang.code(),
        kind = if base(page).is_empty() { "home" } else { base(page) },
        nav = fill(page, if page.lang == Lang::Zh { include_str!("../pages/zh/nav.html") } else { include_str!("../pages/nav.html") }, assets),
        footer = fill(page, if page.lang == Lang::Zh { include_str!("../pages/zh/footer.html") } else { include_str!("../pages/footer.html") }, assets),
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
            assert!(html.contains(r#"<span class="lang-sw" role="group""#), "{} has the language switch", page.slug);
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
                let updated = if page.lang == Lang::Zh { format!("更新于 {UPDATED}") } else { format!("Updated {UPDATED}") };
                assert!(html.contains(&format!(r#"<p class="updated">{updated}</p></aside>"#)));
            }
            // Only the Chinese pages load the Chinese fonts; the English ones never fetch them.
            assert_eq!(html.contains("zh.css") || html.contains("zh-song-subset"), page.lang == Lang::Zh, "{} and the Chinese fonts", page.slug);
            assert!(html.contains(&format!("href=\"{}how/\"", root(page))) && html.contains(&format!("href=\"{own}compare/\"")));
            // One price everywhere it is named: the current version free to download, no beta or terms wording of its own.
            for other in ["Free during beta", "free during beta", "current terms", "测试期间免费", "现行条款"] {
                assert!(!html.contains(other), "{} names another price: {other}", page.slug);
            }
        }
        let page = |slug: &str| render(PAGES.iter().find(|p| p.slug == slug).unwrap(), "", "", &Assets::new());
        let home = page("");
        assert!(home.contains(r#"favicon.svg" type="image/svg+xml""#) && !home.contains("favicon-32"));
        // No App Store badge without a listing (Apple allows it only for a live one): the status instead.
        assert!(!home.contains("Coming soon") && !home.contains(r##"<use href="#appstore-badge"/>"##));
        assert!(home.contains("<b>In TestFlight now</b>") && !home.contains("App Store next") && home.contains("iPadOS 17 or later") && home.contains("Free to download · iPad in TestFlight"));
        assert!(home.contains("On iPad? It’s being tested in TestFlight.") && !home.contains("testflight.apple.com"));
        // One number for the board model, from the app's catalog, on the home page and in the FAQ.
        assert_eq!(board_model_size(), "2.5 GB");
        assert!(home.contains("The board model, 2.5 GB, once") && home.contains("the default board model is 2.5 GB."));
        assert!(home.contains(r##"href="#features">What it does</a>"##) && home.contains(r#"<section class="sec does-sec" id="features">"#) && !home.contains(">Features<"));
        assert!(home.contains(">Try it in your browser</a>") && home.contains("Bring it to") && home.contains("Download Alcyo."));
        for os in ["macos", "windows", "linux"] {
            assert!(home.contains(&format!(r#"<article class="dl-card" data-os="{os}" data-reveal>"#)), "a card for {os}");
        }
        assert!(home.contains("href=\"#download\"") && !home.contains("href=\"../#"));
        assert!(home.contains("Free to download") && !home.contains("Free during beta") && !home.contains("class=\"facts\""));
        assert_eq!(home.matches(r#"<svg class="bfig" data-board=""#).count(), 6, "three scenes, two features and the languages' board, for the page's script to draw");
        // The languages the page names are the ones the app hears: a sentence SenseVoice writes in Hangul is read
        // again as Chinese, or left out (crates/audio), so Korean is not offered.
        assert!(home.contains(r#"id="languages""#) && home.contains("粵語") && !home.contains("한국어") && !home.contains("Korean"));
        assert!(!home.contains("data-relay") && !home.contains("how.js"));
        // How it works lives on its own page now, with its two figures, the result charts and the privacy matrix.
        let how = page("how");
        assert!(how.contains(r#"class="relay" data-relay"#) && how.contains(r#"class="score" data-score"#) && how.contains("../how.js"));
        assert!(how.contains(r#"class="fig-priv""#) && how.matches(r#"class="chart"#).count() >= 4);
        let compare = page("compare");
        assert!(compare.contains(r#"<table class="cmp cmp-full">"#) && compare.contains("href=\"../#download\"") && !compare.contains("Bold marks"));
        let faq = page("faq");
        assert!(faq.contains("href=\"../#download\"") && faq.contains("<details open>") && faq.contains("this version of Alcyo is free to download and use"));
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
        assert!(waiting.contains("当前版本免费 · iPad 版正在 TestFlight 测试") && waiting.contains("<b>正在 TestFlight 测试</b>") && !waiting.contains("接下来上架") && !waiting.contains("appstore-badge"));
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
        // The switch: the page's own language marked, the other a link; nothing sends anyone away by itself.
        assert!(en.contains(r#"<a href="./" lang="en" data-lang="en" aria-current="page">EN</a><a href="zh/" lang="zh-CN" hreflang="zh-CN" data-lang="zh-CN">中文</a>"#));
        assert!(zh.contains(r#"<a href="../" lang="en" hreflang="en" data-lang="en">EN</a><a href="./" lang="zh-CN" data-lang="zh-CN" aria-current="page">中文</a>"#));
        assert!(!zh.contains("location.replace") && !zh.contains("location.href=") && !en.contains("location.replace"));
        let how = render(PAGES.iter().find(|p| p.slug == "how").unwrap(), "", "", &Assets::new());
        assert!(how.contains(r#"<a href="../zh/" lang="zh-CN" hreflang="zh-CN" data-lang="zh-CN">中文</a>"#), "an untranslated page offers the Chinese home page");
        let faq = render(PAGES.iter().find(|p| p.slug == "faq").unwrap(), "", "", &Assets::new());
        assert!(faq.contains(r#"<a href="../zh/faq/" lang="zh-CN" hreflang="zh-CN" data-lang="zh-CN">中文</a>"#), "a translated page offers its translation");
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
        assert!(zh.contains("粤语") && !zh.contains("韩语") && !zh.contains("한국어"));
        // No claim of being the only or the first, and no numbers for accuracy.
        for claim in ["唯一", "第一个", "首个", "只有 Alcyo", "准确率"] {
            assert!(!zh.contains(claim), "the Chinese page says {claim}");
        }
        // The Trunk bundle, one folder down.
        assert_eq!(one_down(r#"<link href="./a.js"><script>import init from './a.js';</script>"#), r#"<link href="../a.js"><script>import init from '../a.js';</script>"#);
    }

    #[test]
    fn the_chinese_documents_are_translations_of_the_english_ones() {
        let page = |slug: &str| render(PAGES.iter().find(|p| p.slug == slug).unwrap(), "", "", &Assets::new());
        for (zh, en) in [("zh/faq", "faq"), ("zh/privacy", "privacy"), ("zh/terms", "terms"), ("zh/compare", "compare")] {
            let html = page(zh);
            assert!(html.contains(&format!(r#"<link rel="canonical" href="https://alcyo.app/{zh}/">"#)));
            assert!(html.contains(&format!(r#"<link rel="alternate" hreflang="en" href="https://alcyo.app/{en}/">"#)) && html.contains(&format!(r#"<link rel="alternate" hreflang="zh-CN" href="https://alcyo.app/{zh}/">"#)));
            assert!(page(en).contains(&format!(r#"<link rel="alternate" hreflang="zh-CN" href="https://alcyo.app/{zh}/">"#)), "{en} names its translation");
            assert!(html.contains(r#"href="../../site.css"#) && html.contains(r##"<a class="btn dark sm" href="../#download">"##), "{zh} sits two folders down");
            assert!(!html.contains("只有 Alcyo"), "{zh} says only Alcyo");
        }
        // The legal pages say that the English one governs, at the top, and link it.
        for (zh, en) in [("zh/privacy", "privacy"), ("zh/terms", "terms")] {
            let html = page(zh);
            let note = format!(r#"<p class="tr-note">本页为译文，如与英文版有出入，以英文版为准。<a href="../../{en}/" hreflang="en" lang="en">English</a></p>"#);
            assert!(html.contains(&note), "{zh} says the English governs");
            assert!(html.find(&note) < html.find("<aside>"));
        }
        // The terms show the same crates as the English page, and the same third-party works.
        let (zh, en) = (page("zh/terms"), page("terms"));
        assert!(zh.contains(crates_list()) && en.contains(crates_list()) && crates_list().contains("crates.io/crates/"));
        assert_eq!(zh.matches("<tr>").count(), en.matches("<tr>").count());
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
            let red_lines = page.content.split(r#"<p class="claim"#).skip(1).chain(page.content.split(r#"<div class="cmp-cta">"#).skip(1));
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
}
