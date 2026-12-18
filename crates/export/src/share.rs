//! What the share sheet offers for an export. Chat apps' share extensions (WeChat, QQ, WhatsApp, Telegram, LINE…)
//! take a picture as PNG, JPEG, HEIC or GIF and a video as MP4 or MOV; an SVG or a WebM is "an unsupported file"
//! to them, or only a file to save. So an SVG is offered to them as a PNG of the same board, and the WebM video as
//! the MP4 made from the same plan, while Save to Files, AirDrop and Mail get the file in the format chosen.

use crate::Kind;

/// The copy made beside an export for the apps that don't take its own format, when there is one. The MP4 only where
/// this machine makes it (Apple's platforms, and Windows with Media Foundation), as chats prefer it to the WebM.
pub fn friendly(kind: Kind) -> Option<Kind> {
    friendly_where(kind, crate::mp4())
}

fn friendly_where(kind: Kind, mp4: bool) -> Option<Kind> {
    match kind {
        Kind::Svg => Some(Kind::Png),
        Kind::LiveVideo if mp4 => Some(Kind::Mp4),
        _ => None,
    }
}

/// The share sheet's item for an export: the file in its own format, and the copy for chats beside it, in the order
/// they are offered. One item, so each target takes the one it understands.
pub fn representations(kind: Kind) -> Vec<Kind> {
    representations_where(kind, crate::mp4())
}

fn representations_where(kind: Kind, mp4: bool) -> Vec<Kind> {
    std::iter::once(kind).chain(friendly_where(kind, mp4)).collect()
}

/// The uniform type identifier Apple's platforms know each format by.
pub fn uti(kind: Kind) -> &'static str {
    match kind {
        Kind::Markdown => "net.daringfireball.markdown",
        Kind::Png => "public.png",
        Kind::Svg => "public.svg-image",
        Kind::Gif => "com.compuserve.gif",
        Kind::LiveVideo => "org.webmproject.webm",
        Kind::Mp4 => "public.mpeg-4",
        Kind::Pdf => "com.adobe.pdf",
        Kind::ReplayPage => "public.html",
        Kind::Wav => "com.microsoft.waveform-audio",
    }
}

/// Whether a share sheet target (its activity type) keeps files as they are, and so gets the export in the format
/// chosen: Save to Files, AirDrop, Mail, and opening in another app (iPadOS), and Finder's AirDrop and Mail (macOS).
/// Every other target, a chat app's extension, Messages or Copy among them, gets the copy for chats.
pub fn keeps_files(activity: &str) -> bool {
    const KEEP: [&str; 6] = [
        "com.apple.DocumentManagerUICore.SaveToFiles",
        "com.apple.UIKit.activity.AirDrop",
        "com.apple.UIKit.activity.Mail",
        "com.apple.UIKit.activity.OpenInIBooks",
        "com.apple.share.AirDrop.send",
        "com.apple.share.Mail.compose",
    ];
    KEEP.contains(&activity) || activity.ends_with(".SaveToFiles") || activity.contains("DocumentManager")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_format_offers_its_own_file_first_and_a_copy_for_chats_where_it_needs_one() {
        assert_eq!(representations_where(Kind::Svg, true), vec![Kind::Svg, Kind::Png]);
        assert_eq!(representations_where(Kind::Svg, false), vec![Kind::Svg, Kind::Png]);
        assert_eq!(representations_where(Kind::LiveVideo, true), vec![Kind::LiveVideo, Kind::Mp4]);
        assert_eq!(representations_where(Kind::LiveVideo, false), vec![Kind::LiveVideo], "no MP4 where none is made");
        for kind in [Kind::Png, Kind::Gif, Kind::Mp4, Kind::Pdf, Kind::Markdown, Kind::ReplayPage] {
            assert_eq!(representations_where(kind, true), vec![kind], "{kind:?} goes as it is");
        }
    }

    #[test]
    fn chats_get_what_they_take() {
        // What chat apps take: pictures as PNG or GIF, video as MP4.
        for kind in [Kind::Png, Kind::Svg, Kind::Gif, Kind::LiveVideo, Kind::Mp4] {
            let chat = *representations_where(kind, true).last().unwrap();
            assert!(matches!(uti(chat), "public.png" | "com.compuserve.gif" | "public.mpeg-4"), "{kind:?} reaches a chat as {}", uti(chat));
        }
    }

    #[test]
    fn files_airdrop_and_mail_keep_the_format_chosen() {
        assert!(keeps_files("com.apple.DocumentManagerUICore.SaveToFiles"));
        assert!(keeps_files("com.apple.UIKit.activity.AirDrop"));
        assert!(keeps_files("com.apple.UIKit.activity.Mail"));
        for chat in ["com.tencent.xin.sharetimeline", "com.tencent.mqq.ShareExtension", "net.whatsapp.WhatsApp.ShareExtension", "ph.telegra.Telegraph.Share", "com.apple.UIKit.activity.Message", "com.apple.UIKit.activity.CopyToPasteboard", ""] {
            assert!(!keeps_files(chat), "{chat}");
        }
    }
}
