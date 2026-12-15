// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Generated offline articles. The original illustration, sample text and synthesized
//! audio are © The Daybrite Project, CC-BY-SA-4.0.
use crate::{escape_html, res};
use std::sync::Arc;

pub(super) const SOURCE: &str = "https://daybrite.dev/";
pub(super) const PLAYER: &str = "https://www.youtube-nocookie.com";

/// Accept only a video identifier. Never put a user-supplied URL into the frame.
pub(super) fn video_id(input: &str) -> Option<String> {
    let value = input.trim();
    let id = if value.len() == 11 {
        value.to_owned()
    } else {
        let url = url::Url::parse(value).ok()?;
        if !matches!(url.scheme(), "https" | "http")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        match url.host_str()? {
            "youtu.be" => url.path().strip_prefix('/')?.to_owned(),
            "youtube.com" | "www.youtube.com" | "m.youtube.com" | "www.youtube-nocookie.com" => {
                let path = url.path();
                if path == "/watch" {
                    url.query_pairs()
                        .find(|(key, _)| key == "v")?
                        .1
                        .into_owned()
                } else {
                    path.strip_prefix("/embed/")
                        .or_else(|| path.strip_prefix("/shorts/"))?
                        .to_owned()
                }
            }
            _ => return None,
        }
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
    .then_some(id)
}

pub(super) fn title(index: usize) -> String {
    match index {
        0 => res::str::reader_title_one(),
        1 => res::str::reader_title_two(),
        _ => res::str::reader_title_three(),
    }
    .format()
}

pub(super) fn document(index: usize, video: &str, allow: bool, downloads: bool) -> Arc<str> {
    let (intro, body, end) = match index {
        0 => (
            res::str::reader_intro_one(),
            res::str::reader_body_one(),
            res::str::reader_end_one(),
        ),
        1 => (
            res::str::reader_intro_two(),
            res::str::reader_body_two(),
            res::str::reader_end_two(),
        ),
        _ => (
            res::str::reader_intro_three(),
            res::str::reader_body_three(),
            res::str::reader_end_three(),
        ),
    };
    let text = |t: day::LocalizedText| escape_html(&t.format());
    let title = escape_html(&title(index));
    let edition = text(res::str::reader_edition(res::str::ReaderEdition {
        journal: res::str::reader_journal().format(),
        number: (index + 1) as i64,
    }));
    let player = if let Some(id) = video_id(video) {
        if allow {
            format!(
                r#"<iframe class="player" title="{}" src="{PLAYER}/embed/{id}?playsinline=1" referrerpolicy="strict-origin-when-cross-origin" allow="encrypted-media; picture-in-picture; fullscreen" allowfullscreen></iframe>"#,
                text(res::str::reader_video_title())
            )
        } else {
            format!("<aside>{}</aside>", text(res::str::reader_blocked_video()))
        }
    } else {
        String::new()
    };
    let message = |sender: &str, caption: day::LocalizedText| {
        format!(
            r#"<button id="send" onclick="send(this)" data-sender="{sender}" data-no="{}" data-missing="{}">{}</button>
        <output id="result"></output><script>{MESSAGE}</script>"#,
            text(res::str::reader_rejected()),
            text(res::str::reader_no_bridge()),
            text(caption)
        )
    };
    let download = if downloads {
        format!(
            r#"<a id="download" download="field-notes.wav" hidden>{}</a>"#,
            text(res::str::reader_download())
        )
    } else {
        String::new()
    };
    let child = format!(
        r#"<!doctype html><meta charset="utf-8"><style>{BUTTONS}body{{margin:0;color-scheme:light dark;font:14px system-ui}}</style>{}"#,
        message("child", res::str::reader_child())
    );
    format!(r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title}</title><style>{STYLE}{BUTTONS}</style></head>
<body data-article="{index}"><main>
<header><b>{edition}</b><span id="injected" hidden>{injected}</span></header>
{player}
<section><div><h1>{title}</h1><p class="lead">{intro}</p></div><div class="art" aria-hidden="true"><i></i></div></section>
<div class="sound"><label for="sound">{listen}</label><audio controls loop id="sound"></audio></div>
<p>{body}</p><aside class="notice">{notice}</aside><p>{end}</p>
<footer>{download}<a id="advance" href="webviewdemo://next">{next}</a><a id="source" href="{SOURCE}">{source}</a></footer>
<h2 id="bridge">{bridge}</h2>
<div>{main_message}</div>
<iframe id="child" title="{frame}" srcdoc="{child}"></iframe>
<button id="prompt" data-question="{question}" onclick="this.nextElementSibling.textContent=prompt(this.dataset.question) || ''">{prompt}</button><output></output>
</main><script>{AUDIO}</script></body></html>"#,
    intro=text(intro),body=text(body),end=text(end),listen=text(res::str::reader_sound()),
    notice=text(res::str::reader_promo()),next=text(res::str::reader_next()),source=text(res::str::reader_source()),
    bridge=text(res::str::reader_bridge()), main_message=message("main",res::str::reader_top()),
    frame=text(res::str::reader_child()),child=escape_html(&child),prompt=text(res::str::reader_prompt()),
    question=text(res::str::reader_question()),injected=text(res::str::reader_injected())).into()
}

const MESSAGE: &str = r"
async function send(button) {
    const output = document.getElementById('result');
    if (!window.dayMessage) { output.textContent = button.dataset.missing; return; }
    output.textContent = button.dataset.no;
    try {
        const reply = await window.dayMessage('fieldNote',button.dataset.sender);
        if (reply) output.textContent = reply;
    } catch {}
}";

// Generate a short 8-bit PCM arpeggio locally. A real audio element exercises
// native media suspension, including on platforms that use script emulation.
const AUDIO: &str = r"
(() => {
    const rate=8000, count=rate*4, bytes=new Uint8Array(44+count), data=new DataView(bytes.buffer);
    function tag(at,s) { for (let i=0;i<s.length;i++) bytes[at+i]=s.charCodeAt(i); }
    tag(0,'RIFF'); data.setUint32(4,36+count,true); tag(8,'WAVEfmt ');
    data.setUint32(16,16,true); data.setUint16(20,1,true); data.setUint16(22,1,true);
    data.setUint32(24,rate,true); data.setUint32(28,rate,true);
    data.setUint16(32,1,true); data.setUint16(34,8,true); tag(36,'data'); data.setUint32(40,count,true);
    const notes = [262,330,392,494,523,494,392,330];
    for(let i=0;i<count;i++){
        const t=i/rate, phase=t%0.5, pitch=notes[Math.floor(t*2)]*(1+Number(document.body.dataset.article)/8);
        bytes[44+i]=128+30*Math.sin(2*Math.PI*pitch*phase)*Math.min(1,phase*80)*Math.exp(-7*phase);
    }
    const src=URL.createObjectURL(new Blob([bytes],{type:'audio/wav'}));
    document.getElementById('sound').src=src;
    const link=document.getElementById('download');
    if (link) {link.href=src;link.hidden=false;}
})();";

const BUTTONS: &str = r"
button{font:600 14px system-ui;padding:8px 12px;color:inherit;border:1px solid #819a9a;border-radius:9px;background:transparent}
button:hover{background:#65b79d26}output{font:14px system-ui;margin-inline-start:10px}";
const STYLE: &str = r"
:root{color-scheme:light dark;--accent:#036d68;--soft:#eff6f4;--ink:#203d40}
body{margin:0;color:var(--ink);font:18px/1.6 Georgia,serif}
main{max-width:780px;margin:auto;padding:22px clamp(18px,5vw,48px) 44px}
header,footer,.sound{display:flex;align-items:center;justify-content:space-between;gap:12px}
header{font:600 11px system-ui;letter-spacing:1.6px;text-transform:uppercase;color:var(--accent);border-bottom:1px solid #719a9766;padding-bottom:10px}
header span{font-weight:400;letter-spacing:0;text-transform:none}
section{display:grid;grid-template-columns:1.65fr 1fr;gap:6%;align-items:center;margin:18px 0}
h1{font-size:clamp(32px,5vw,52px);letter-spacing:-.04em;line-height:1.04;margin:0 0 12px}
.lead{margin:0;line-height:1.38;font-style:italic}
.art{position:relative;overflow:hidden;min-height:138px;border-radius:72px 72px 6px 6px;
background:radial-gradient(circle at 64% 35%,#fff7c7 0 12%,transparent 12.6%),linear-gradient(#84c6ce,#ffe4bc 62%,#51a7ae 62%)}
.art:before,.art:after,.art i{content:'';position:absolute;inset:0;background:#40878a;clip-path:polygon(0% 34%,60% 65%,100% 48%,100% 76%,0 67%)}
.art:after{background:#14545f;clip-path:polygon(0 85%,43% 95%,100% 80%,100% 100%,0 100%)}
.art i{z-index:1;background:#fcf2d0;clip-path:polygon(35% 72%,55% 72%,50% 78%,40% 78%,35% 72%,44% 70%,44% 49%,53% 70%,35% 70%)}
body[data-article='1'] .art{filter:hue-rotate(45deg)}body[data-article='1'] .art i{background:#31515e;clip-path:polygon(0 100%,38% 32%,76% 91%,90% 75%,100% 100%)}
body[data-article='2'] .art{filter:hue-rotate(-60deg)}body[data-article='2'] .art i{clip-path:ellipse(17% 30% at 36% 66%);background:#1a6060}
.sound,aside{background:var(--soft);padding:8px 14px;border-radius:12px;font:14px system-ui}
.sound{flex-wrap:wrap;font-weight:600}audio{height:38px;min-width:135px;max-width:100%;flex:1 1 210px}
footer{flex-wrap:wrap}footer,a,h2{color:var(--accent);font:600 15px system-ui}h2{margin-top:32px}
iframe{display:block;border:none;width:100%;margin:10px 0;height:46px}.player{height:auto;aspect-ratio:16/9;margin-top:20px}
@media(max-width:500px){section{display:block}.art{display:none}header span{display:none}}
@media(prefers-color-scheme:dark){:root{--ink:#e2eeeb;--accent:#86e0cf;--soft:#233736}}
@media print{.sound,button,output,iframe,aside,h2,footer,header span{display:none}}";

#[cfg(test)]
mod tests {
    use super::video_id;
    #[test]
    fn player_input_never_controls_the_origin_or_attributes() {
        for input in [
            "abCDEF_g-12",
            "https://youtu.be/abCDEF_g-12?t=1",
            "https://www.youtube.com/watch?v=abCDEF_g-12&list=x",
            "https://youtube.com/shorts/abCDEF_g-12",
        ] {
            assert_eq!(video_id(input).as_deref(), Some("abCDEF_g-12"));
        }
        for input in [
            "https://youtu.be.evil/abCDEF_g-12",
            "https://youtu.be/abCDEF_g-12/x",
            "javascript:alert(1)",
            "' onload='x",
            "https://user@youtube.com/watch?v=abCDEF_g-12",
        ] {
            assert_eq!(video_id(input), None);
        }
    }
}
