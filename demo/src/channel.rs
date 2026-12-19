// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! The bundled home page offers a localized command. The echo and byte-pattern
//! endpoints below are synthetic fixtures for the cross-toolkit walkthrough.
use super::{JsHandle, res};
use day_piece_webview::{DocumentCommand, WebChannel};
use serde_json::json;

pub(super) fn home(js: JsHandle) -> WebChannel {
    let channel = WebChannel::new();
    channel.document_menu(
        [DocumentCommand::new("select", res::str::select_status().format()).target("status")],
        move |action| {
            day::task(async move {
                let _ = js
                    .eval(format!(
                        "window.dayDemoSelect && window.dayDemoSelect({},{})",
                        action.x, action.y
                    ))
                    .await;
            });
        },
    );
    let received = std::rc::Rc::new(std::cell::Cell::new(0));
    let offset = received.clone();
    channel.on_bytes(move |block| {
        let offset = offset.clone();
        async move {
            if block.method != "pattern"
                || (block.offset != 0 && offset.get() != block.offset)
                || !block
                    .bytes
                    .iter()
                    .enumerate()
                    .all(|(i, &v)| v == (block.offset as usize + i) as u8)
            {
                return Err("Pattern".into());
            }
            offset.set(block.offset + block.bytes.len() as u64);
            Ok(())
        }
    });
    channel.on_request(move |method, value| {
        let count = received.get();
        async move {
            match method.as_str() {
                "echo" => Ok(value),
                "count" => Ok(json!(count)),
                "pending" => std::future::pending().await,
                "capabilities" => {
                    let c = js.capabilities().await.map_err(|e| e.to_string())?;
                    Ok(
                        json!({"generation":c.generation, "channel":format!("{:?}",c.channel),
                        "configured":c.channel_configured && c.menu_configured, "transport":format!("{:?}",c.transport),
                        "documentStart":format!("{:?}",c.document_start),"gone":format!("{:?}",c.renderer_gone),
                        "stream":format!("{:?}",c.streaming),"menu":format!("{:?}",c.document_menu),
                        "binary":format!("{:?}",c.binary),"source":format!("{:?}",c.message_source),
                        "worker":format!("{:?}",c.blob_workers),"wasm":format!("{:?}",c.wasm),
                        "chooser":format!("{:?}",c.file_chooser)}),
                    )
                }
                _ => Err("Unhandled".into()),
            }
        }
    });
    channel.on_ready(move |channel| {
        day::task(async move {
            // The fixture starts transfers only when requested by the walkthrough.
            let Ok(true) = channel.request::<_, bool>("fixture", ()).await else {
                return;
            };
            let result = channel
                .send_stream(
                    "pattern",
                    (0..3).map(|_| (0..32768).map(|i| i as u8).collect::<Vec<_>>()),
                )
                .await;
            let _ = channel
                .request::<_, serde_json::Value>("complete", result.is_ok())
                .await;
        });
    });
    channel
}
