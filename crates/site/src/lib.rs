//! The website's interactions. crates/site-gen renders every page at build time, landing/site.css sets its
//! look, and this brings the home page to life: the stroke field, the live board, and figures that move
//! while they are on screen, among them the still boards the scenes and features show. Trunk builds it.

mod board;
mod field;
mod pen;
mod scenes;
mod sketch;
mod util;

use util::{add_class, doc, observer, qa, still};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// Sections rise into place once, as they come into view.
fn reveals() {
    let reveal = qa("[data-reveal]");
    if still() {
        for e in &reveal {
            add_class(e, "in");
        }
    } else {
        let io = observer(Some("0px 0px -8% 0px"), None, |entry, io| {
            if entry.is_intersecting() {
                add_class(&entry.target(), "in");
                io.unobserve(&entry.target());
            }
        });
        for e in &reveal {
            io.observe(e);
        }
    }
}

/// The iPad picture settles in once it has loaded; CSS does the fade, this says when.
fn pictures() {
    for img in qa(".ipad img") {
        let Some(i) = img.dyn_ref::<web_sys::HtmlImageElement>() else { continue };
        if still() || (i.complete() && i.natural_width() > 0) {
            add_class(&img, "ld");
            continue;
        }
        for event in ["load", "error"] {
            let img = img.clone();
            util::on_passive(&img.clone(), event, move |_| add_class(&img, "ld"));
        }
    }
}

/// The still boards the page names, each drawn as it nears the screen, well before it is revealed; all at once
/// when the page holds still.
fn still_boards() {
    let draw = |svg: &web_sys::Element| {
        if let Some(board) = svg.get_attribute("data-board").as_deref().and_then(scenes::board) {
            svg.set_inner_html(&board.strokes());
        }
    };
    let boards = qa("svg[data-board]");
    if still() {
        boards.iter().for_each(draw);
        return;
    }
    let io = observer(Some("600px 0px"), None, move |entry, io| {
        if entry.is_intersecting() {
            draw(&entry.target());
            io.unobserve(&entry.target());
        }
    });
    for svg in &boards {
        io.observe(svg);
    }
}

/// The systems the downloads tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum System {
    Mac,
    Windows,
    Linux,
    /// An iPad, which no desktop package is for. iPadOS names itself a Mac, so it is told by its touch screen.
    IPad,
    /// A phone, a Chromebook, or something not known.
    Other,
}

/// The visitor's system, from the browser's user agent, platform and touch points.
fn system(agent: &str, platform: &str, touch_points: i32) -> System {
    let mac_like = agent.contains("Macintosh") || platform.starts_with("Mac");
    if agent.contains("iPad") || (mac_like && touch_points > 1) {
        System::IPad
    } else if ["iPhone", "iPod", "Android", "CrOS"].iter().any(|s| agent.contains(s)) {
        System::Other
    } else if agent.contains("Windows") || platform.starts_with("Win") {
        System::Windows
    } else if mac_like {
        System::Mac
    } else if agent.contains("Linux") || agent.contains("X11") || platform.starts_with("Linux") {
        System::Linux
    } else {
        System::Other
    }
}

/// The app's screens in the opening are laid out at their device's size in points (`data-w` wide) and scaled
/// to their frame, again whenever the window changes size; one the page hides keeps its last scale.
fn screens() {
    let fits = qa(".fit[data-w]");
    if fits.is_empty() {
        return;
    }
    let fit = move || {
        for f in &fits {
            let w: f64 = f.get_attribute("data-w").and_then(|w| w.parse().ok()).unwrap_or(0.0);
            let k = f64::from(f.client_width()) / w;
            if k.is_finite() && k > 0.0 {
                util::set_style(f, "--k", &format!("{k:.5}"));
            }
        }
    };
    fit();
    util::on_passive(&util::win(), "resize", move |_| fit());
}

/// Hero button labels and icon IDs tailored to the visitor's system and page language.
fn hero_buttons(sys: System, zh: bool) -> Option<(&'static str, &'static str, &'static str, &'static [&'static str], &'static str)> {
    match (sys, zh) {
        (System::Mac, _) => None,
        (System::Windows, false) => Some(("i-windows-logo", "Download for Windows", "windows", &["i-apple-logo", "i-linux-logo"], "macOS & Linux")),
        (System::Windows, true) => Some(("i-windows-logo", "下载 Windows 版", "windows", &["i-apple-logo", "i-linux-logo"], "macOS 和 Linux")),
        (System::Linux, false) => Some(("i-linux-logo", "Download for Linux", "linux", &["i-apple-logo", "i-windows-logo"], "macOS & Windows")),
        (System::Linux, true) => Some(("i-linux-logo", "下载 Linux 版", "linux", &["i-apple-logo", "i-windows-logo"], "macOS 和 Windows")),
        (System::IPad, false) => Some(("i-ipad", "See Alcyo for iPad", "#ipad", &[], "Try it in your browser")),
        (System::IPad, true) => Some(("i-ipad", "查看 iPad 版", "#ipad", &[], "在浏览器里试试")),
        (System::Other, false) => Some(("", "Try it in your browser", "demo", &[], "Desktop downloads")),
        (System::Other, true) => Some(("", "在浏览器里试试", "demo", &[], "查看电脑版下载")),
    }
}

fn adapt_cta(section: &web_sys::Element, sys: System) {
    let zh = doc().document_element().and_then(|e| e.get_attribute("lang")).is_some_and(|l| l.starts_with("zh"));
    let Some((icon, label, target, sec_icons, sec_label)) = hero_buttons(sys, zh) else { return };
    let demo_href = doc()
        .query_selector("a.hero-try")
        .ok()
        .flatten()
        .and_then(|a| a.get_attribute("href"))
        .unwrap_or_else(|| if zh { "../demo/".into() } else { "demo/".into() });
    let primary_href = match target {
        "windows" | "linux" => section
            .query_selector(&format!(r#".dl-card[data-os="{target}"] a.btn"#))
            .ok()
            .flatten()
            .and_then(|a| a.get_attribute("href"))
            .unwrap_or_else(|| "#download".into()),
        "demo" => demo_href.clone(),
        other => other.into(),
    };
    let sec_href = if sys == System::IPad { demo_href } else { "#download".into() };
    let lead_svg = if icon.is_empty() {
        String::new()
    } else {
        format!(r##"<svg class="ic"><use href="#{icon}"/></svg>"##)
    };
    let sec_svgs: String = sec_icons.iter().map(|id| format!(r##"<svg class="ic"><use href="#{id}"/></svg>"##)).collect();
    if let Some(hero) = doc().get_element_by_id("get-hero") {
        hero.set_inner_html(&format!(
            r##"<a class="btn dark" href="{primary_href}">{lead_svg}{label}<svg class="ic arrow"><use href="#i-arrow"/></svg></a><a class="btn ghost" href="{sec_href}">{sec_svgs}{sec_label}</a>"##
        ));
    }
    if matches!(sys, System::IPad | System::Other) {
        if let Ok(Some(wrap)) = doc().query_selector(".hero-try-wrap") {
            util::set_style(&wrap, "display", "none");
        }
    }
    if matches!(sys, System::Windows | System::Linux | System::IPad) {
        if let Ok(Some(final_btn)) = doc().query_selector(".final .get .btn.dark") {
            let _ = final_btn.set_attribute("href", &primary_href);
            final_btn.set_inner_html(&format!(r##"{label}<svg class="ic arrow"><use href="#i-arrow"/></svg>"##));
        }
    }
}

/// The downloads put the visitor's system first, marked, with the dark button; the first-start bar names its
/// package's size. On an iPad, the iPad's line comes first instead. Without scripts the cards keep their order.
fn downloads() {
    let Some(section) = doc().get_element_by_id("download") else { return };
    let nav = util::win().navigator();
    let sys = system(&nav.user_agent().unwrap_or_default(), &nav.platform().unwrap_or_default(), nav.max_touch_points());
    adapt_cta(&section, sys);
    let key = match sys {
        System::Mac => "macos",
        System::Windows => "windows",
        System::Linux => "linux",
        System::IPad => return add_class(&section, "on-ipad"),
        System::Other => return,
    };
    let Ok(Some(card)) = section.query_selector(&format!(r#".dl-card[data-os="{key}"]"#)) else { return };
    add_class(&card, "is-yours");
    if let Some(grid) = card.parent_element() {
        let _ = grid.prepend_with_node_1(&card);
    }
    if let Ok(Some(button)) = card.query_selector(".btn") {
        let _ = button.class_list().replace("ghost", "dark");
    }
    let size = card.query_selector(".btn small").ok().flatten().and_then(|s| s.text_content()).filter(|s| !s.is_empty());
    if let (Some(size), Some(app)) = (size, doc().get_element_by_id("app-size")) {
        util::set_text(&app, &size);
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    still_boards();
    downloads();
    reveals();
    pictures();
    screens();
    // The word fields wait for their words, which load once the page has painted.
    if let Some(c) = doc().get_element_by_id("field") {
        let url = c.get_attribute("data-glyphs").unwrap_or_default();
        wasm_bindgen_futures::spawn_local(async move {
            let Some(words) = field::load(&url).await else { return };
            if let Some(c2) = doc().get_element_by_id("field2") {
                field::start(c2, None, &field::FULL, words.clone(), (0.55, 0.5), (0.55, 0.5), false);
            }
            field::start(c, doc().get_element_by_id("field-back"), &field::DEPTH, words, (0.8, 0.44), (0.75, 0.08), true);
        });
    }
    if doc().get_element_by_id("board").is_some() {
        board::live();
    }
    for svg in qa("svg[data-fig]") {
        board::once(svg);
    }
}

#[cfg(test)]
mod tests {
    use super::{hero_buttons, system, System};

    #[test]
    fn the_visitors_system_is_told_apart() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
        assert_eq!(system(mac, "MacIntel", 0), System::Mac);
        // iPadOS asks for the desktop site as a Mac; its touch screen gives it away.
        assert_eq!(system(mac, "MacIntel", 5), System::IPad);
        assert_eq!(system("Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15", "iPad", 5), System::IPad);
        assert_eq!(system("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15", "iPhone", 5), System::Other);
        assert_eq!(system("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0", "Win32", 0), System::Windows);
        assert_eq!(system("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/131.0", "Linux x86_64", 0), System::Linux);
        assert_eq!(system("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/131.0 Mobile", "Linux armv8l", 5), System::Other);
        assert_eq!(system("Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36", "Linux x86_64", 0), System::Other);
        assert_eq!(system("", "", 0), System::Other);
    }

    #[test]
    fn hero_buttons_adapt_to_each_system_and_language() {
        assert!(hero_buttons(System::Mac, false).is_none());
        assert!(hero_buttons(System::Mac, true).is_none());
        let win_en = hero_buttons(System::Windows, false).unwrap();
        assert_eq!((win_en.0, win_en.1, win_en.2, win_en.4), ("i-windows-logo", "Download for Windows", "windows", "macOS & Linux"));
        let win_zh = hero_buttons(System::Windows, true).unwrap();
        assert_eq!((win_zh.1, win_zh.4), ("下载 Windows 版", "macOS 和 Linux"));
        let lin_en = hero_buttons(System::Linux, false).unwrap();
        assert_eq!((lin_en.0, lin_en.1, lin_en.2, lin_en.4), ("i-linux-logo", "Download for Linux", "linux", "macOS & Windows"));
        let lin_zh = hero_buttons(System::Linux, true).unwrap();
        assert_eq!((lin_zh.1, lin_zh.4), ("下载 Linux 版", "macOS 和 Windows"));
        let ipad_en = hero_buttons(System::IPad, false).unwrap();
        assert_eq!((ipad_en.0, ipad_en.1, ipad_en.2, ipad_en.4), ("i-ipad", "See Alcyo for iPad", "#ipad", "Try it in your browser"));
        let ipad_zh = hero_buttons(System::IPad, true).unwrap();
        assert_eq!((ipad_zh.1, ipad_zh.4), ("查看 iPad 版", "在浏览器里试试"));
        let other_en = hero_buttons(System::Other, false).unwrap();
        assert_eq!((other_en.0, other_en.1, other_en.2, other_en.4), ("", "Try it in your browser", "demo", "Desktop downloads"));
        let other_zh = hero_buttons(System::Other, true).unwrap();
        assert_eq!((other_zh.1, other_zh.4), ("在浏览器里试试", "查看电脑版下载"));
    }
}
