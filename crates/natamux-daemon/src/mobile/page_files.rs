//! The files of the phone page (`page/`), built into the daemon.

use http_body_util::Full;
use hyper::body::Bytes;
use hyper::header::{CONTENT_TYPE, HeaderValue};

use crate::http::errors::Answer;

const HTML: &str = "text/html; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const FONT: &str = "font/ttf";

macro_rules! lilex {
    ($face:literal) => {
        concat!(
            "../../../natamux-app/assets/fonts/lilex/Lilex-",
            $face,
            ".ttf"
        )
    };
}

fn page(kind: &'static str, body: &'static [u8]) -> Answer {
    let mut answer = Answer::new(Full::new(Bytes::from_static(body)));
    answer
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    answer
}

pub(super) fn static_file(path: &str) -> Option<Answer> {
    let text = |kind, body: &'static str| page(kind, body.as_bytes());
    Some(match path {
        "/" => text(HTML, include_str!("page/index.html")),
        "/app.js" => text(JS, include_str!("page/app.js")),
        "/term.js" => text(JS, include_str!("page/term.js")),
        "/theme.js" => text(JS, include_str!("page/theme.js")),
        "/runs.js" => text(JS, include_str!("page/runs.js")),
        "/pick.js" => text(JS, include_str!("page/pick.js")),
        "/motion.js" => text(JS, include_str!("page/motion.js")),
        "/session.js" => text(JS, include_str!("page/session.js")),
        "/push.js" => text(JS, include_str!("page/push.js")),
        "/sw.js" => text(JS, include_str!("page/sw.js")),
        "/reply.js" => text(JS, include_str!("page/reply.js")),
        "/approve.js" => text(JS, include_str!("page/approve.js")),
        "/stop.js" => text(JS, include_str!("page/stop.js")),
        "/prompt.js" => text(JS, include_str!("page/prompt.js")),
        "/banner.js" => text(JS, include_str!("page/banner.js")),
        "/ended.js" => text(JS, include_str!("page/ended.js")),
        "/pr.js" => text(JS, include_str!("page/pr.js")),
        "/changes.js" => text(JS, include_str!("page/changes.js")),
        "/footer.js" => text(JS, include_str!("page/footer.js")),
        "/newtask-rules.js" => text(JS, include_str!("page/newtask-rules.js")),
        "/newtask-data.js" => text(JS, include_str!("page/newtask-data.js")),
        "/newtask.js" => text(JS, include_str!("page/newtask.js")),
        "/questions.js" => text(JS, include_str!("page/questions.js")),
        "/app.css" => text(CSS, include_str!("page/app.css")),
        "/term.css" => text(CSS, include_str!("page/term.css")),
        "/newtask.css" => text(CSS, include_str!("page/newtask.css")),
        "/questions.css" => text(CSS, include_str!("page/questions.css")),
        "/manifest.webmanifest" => text(
            "application/manifest+json",
            include_str!("page/manifest.webmanifest"),
        ),
        "/icon.png" => page("image/png", include_bytes!("page/icon.png")),
        // The desktop terminal's built-in font, so the phone draws the same letters (T-0498).
        "/lilex-regular.ttf" => page(FONT, include_bytes!(lilex!("Regular"))),
        "/lilex-bold.ttf" => page(FONT, include_bytes!(lilex!("Bold"))),
        "/lilex-italic.ttf" => page(FONT, include_bytes!(lilex!("Italic"))),
        "/lilex-bolditalic.ttf" => page(FONT, include_bytes!(lilex!("BoldItalic"))),
        _ => return None,
    })
}
