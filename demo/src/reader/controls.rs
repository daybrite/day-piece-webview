// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
use super::*;
use day_piece_webview::{EvalError, content_rules_support, user_script_support};

#[derive(Clone, Copy)]
enum Action {
    Find(bool),
    Pause(bool),
    Pdf,
    Image,
    Print,
    Cookie(Option<bool>),
    Timing,
    History,
}

fn capability(support: Support) -> String {
    match support {
        Support::Native => res::str::support_native(),
        Support::Emulated => res::str::support_emulated(),
        Support::Unsupported => res::str::support_unsupported(),
    }
    .format()
}

impl Lab {
    fn run(self, action: Action) {
        let version = self.revision.get_untracked();
        self.result.set(res::str::reader_busy().format());
        day::task(async move {
            let result = self.perform(action).await;
            if self.revision.try_get() != Some(version) {
                return;
            }
            match result {
                Ok(text) if matches!(action, Action::Timing) => {
                    self.report.set(text);
                    self.result.set(String::new());
                }
                Ok(text) => self.result.set(text),
                Err(EvalError::Unsupported) => {
                    self.result.set(res::str::reader_unsupported().format());
                }
                Err(_) => self.result.set(res::str::reader_failed().format()),
            }
        });
    }

    async fn perform(self, action: Action) -> Result<String, EvalError> {
        let js = self.browser.js;
        let result = match action {
            Action::Find(backwards) => {
                let text = self.query.get_untracked();
                let found = js.find_in_page(&text, backwards).await?;
                if text.is_empty() {
                    return Ok(String::new());
                }
                if found {
                    res::str::reader_found()
                } else {
                    res::str::reader_missing()
                }
            }
            Action::Pause(true) => {
                js.pause_all_media().await?;
                res::str::reader_suspended()
            }
            Action::Pause(false) => {
                js.resume_all_media().await?;
                res::str::reader_resumed()
            }
            Action::Pdf | Action::Image => {
                let (bytes, name, kind, ext) = if matches!(action, Action::Pdf) {
                    (
                        js.pdf().await?,
                        "article.pdf",
                        res::str::reader_pdf_type(),
                        "pdf",
                    )
                } else {
                    (
                        js.snapshot(0).await?,
                        "page.png",
                        res::str::reader_png_type(),
                        "png",
                    )
                };
                let count = bytes.len() as i64;
                if save_file(bytes)
                    .suggested_name(name)
                    .filter(kind.format(), &[ext])
                    .await
                    .is_some()
                {
                    res::str::reader_saved(count)
                } else {
                    res::str::reader_cancelled()
                }
            }
            Action::Print => {
                js.print().await?;
                res::str::reader_print_requested()
            }
            Action::Cookie(setting) => {
                if let Some(value) = setting {
                    let cookie = if value {
                        "day_demo=present; Secure; Path=/; SameSite=Strict"
                    } else {
                        "day_demo=; Max-Age=0; Secure; Path=/"
                    };
                    js.set_cookie(ORIGIN, cookie).await?;
                }
                let header = js.cookie_header(ORIGIN).await?;
                if header
                    .split(';')
                    .any(|part| part.trim() == "day_demo=present")
                {
                    res::str::reader_cookie_yes()
                } else {
                    res::str::reader_cookie_no()
                }
            }
            Action::Timing => return Ok(timing(&js.diagnostics().await?)),
            Action::History => {
                let state = js.navigation_state().await?;
                let flag = |value| if value { "yes" } else { "no" };
                res::str::page_summary(res::str::PageSummary {
                    progress: (self.browser.page.get_untracked().progress * 100.).round() as i64,
                    back: flag(state.can_go_back),
                    forward: flag(state.can_go_forward),
                })
            }
        };
        Ok(result.format())
    }

    pub(crate) fn controls(self, reader: bool, renderer: WebRenderer, compact: bool) -> impl Piece {
        let tab = self.tab;
        let mut choices = vec![
            (Panel::Find, res::str::reader_find()),
            (Panel::Playback, res::str::reader_media()),
            (Panel::Page, res::str::reader_page()),
        ];
        if reader {
            choices.insert(0, (Panel::Article, res::str::reader_article()));
            choices.push((Panel::Rules, res::str::reader_policy()));
            choices.push((Panel::Cookies, res::str::reader_storage()));
        }
        choices.push((Panel::Activity, res::str::reader_activity()));
        let panels = picker_optional(self.panel, choices);
        let panels = if compact {
            panels.menu()
        } else {
            panels.segmented()
        };
        column((
            row((
                panels
                    .id(tab_widget_id!(tab, reader_panel, reader_panel_tab))
                    .grow(Dimension::Width),
                button(res::str::reader_close())
                    .icon(crate::res::vectors::xmark.symbol())
                    .icon_only()
                    .compact()
                    .action(move || self.panel.set(None))
                    .id(tab_widget_id!(tab, reader_close, reader_close_tab)),
            ))
            .spacing(8.)
            .align(VAlign::Center),
            keyed(
                move || self.panel.get(),
                move |panel| {
                    let height = match panel {
                        Panel::Article | Panel::Cookies => {
                            if compact {
                                90.
                            } else {
                                60.
                            }
                        }
                        Panel::Find | Panel::Rules => {
                            if compact {
                                128.
                            } else {
                                94.
                            }
                        }
                        Panel::Playback if !reader => 64.,
                        _ => 150.,
                    };
                    let panel = match *panel {
                        Panel::Article => self.articles().any(),
                        Panel::Find => self.find(renderer).any(),
                        Panel::Playback => self.playback(renderer, reader).any(),
                        Panel::Page => self.settings(renderer, reader).any(),
                        Panel::Rules => self.policies().any(),
                        Panel::Cookies => self.cookies().any(),
                        Panel::Activity => self.activity(renderer).any(),
                    };
                    scroll(panel).max_height(height)
                },
            ),
            label(move || {
                let text = self.result.get();
                if text.is_empty() {
                    self.doc.get()
                } else {
                    text
                }
            })
            .font(Font::Caption)
            .single_line()
            .id(tab_widget_id!(tab, reader_result, reader_result_tab)),
        ))
        .spacing(6.)
        .padding(Insets::symmetric(12., 8.))
    }

    fn articles(self) -> impl Piece {
        let tab = self.tab;
        column((
            row((
                picker(
                    self.mode,
                    [
                        (Mode::Live, res::str::reader_swap()),
                        (Mode::Fresh, res::str::reader_fresh()),
                        (Mode::Manual, res::str::reader_manual()),
                    ],
                )
                .id(tab_widget_id!(tab, reader_mode, reader_mode_tab)),
                button(res::str::reader_next())
                    .compact()
                    .action(move || self.next())
                    .id(tab_widget_id!(tab, reader_next, reader_next_tab)),
                when(
                    move || self.mode.get() == Mode::Manual,
                    move || {
                        button(res::str::reader_apply())
                            .action(move || self.browser.go.notify())
                            .id(tab_widget_id!(tab, reader_apply, reader_apply_tab))
                    },
                ),
            ))
            .spacing(8.),
            label(move || {
                match self.mode.get() {
                    Mode::Live => res::str::reader_auto_help(),
                    Mode::Fresh => res::str::reader_fresh_help(),
                    Mode::Manual => res::str::reader_manual_help(),
                }
                .format()
            })
            .font(Font::Footnote),
        ))
        .align(HAlign::Leading)
        .spacing(6.)
    }

    fn find(self, renderer: WebRenderer) -> impl Piece {
        let tab = self.tab;
        let available = renderer.find_support() != Support::Unsupported;
        column((
            row((
                text_field(self.query)
                    .placeholder(res::str::reader_query())
                    .on_submit(move || self.run(Action::Find(false)))
                    .grow(Dimension::Width)
                    .id(tab_widget_id!(tab, reader_query, reader_query_tab)),
                button(res::str::reader_previous_match())
                    .icon(crate::res::vectors::chevron_backward.symbol())
                    .icon_only()
                    .compact()
                    .enabled(available)
                    .action(move || self.run(Action::Find(true)))
                    .id(tab_widget_id!(
                        tab,
                        reader_previous_match,
                        reader_previous_match_tab
                    )),
                button(res::str::reader_next_match())
                    .icon(crate::res::vectors::chevron_forward.symbol())
                    .icon_only()
                    .compact()
                    .enabled(available)
                    .action(move || self.run(Action::Find(false)))
                    .id(tab_widget_id!(
                        tab,
                        reader_next_match,
                        reader_next_match_tab
                    )),
                button(res::str::reader_clear()).compact().action(move || {
                    self.query.set(String::new());
                    self.run(Action::Find(false));
                }),
            ))
            .spacing(6.),
            row((
                button(res::str::reader_pdf())
                    .enabled(renderer.pdf_support() != Support::Unsupported)
                    .action(move || self.run(Action::Pdf))
                    .id(tab_widget_id!(tab, reader_pdf, reader_pdf_tab)),
                button(res::str::reader_png())
                    .enabled(!cfg!(any(feature = "dom", feature = "arkui")))
                    .action(move || self.run(Action::Image))
                    .id(tab_widget_id!(tab, reader_png, reader_png_tab)),
                button(res::str::reader_print())
                    .enabled(renderer.print_support() != Support::Unsupported)
                    .action(move || self.run(Action::Print))
                    .id(tab_widget_id!(tab, reader_print, reader_print_tab)),
            ))
            .spacing(6.),
            label(res::str::reader_snapshot_help()).font(Font::Footnote),
        ))
        .spacing(6.)
        .align(HAlign::Leading)
    }

    fn playback(self, renderer: WebRenderer, reader: bool) -> impl Piece {
        let tab = self.tab;
        let available = renderer.media_suspension_support() != Support::Unsupported;
        column((
            row((
                button(res::str::reader_suspend())
                    .enabled(move || available && !self.hold.get())
                    .action(move || self.run(Action::Pause(true)))
                    .id(tab_widget_id!(tab, reader_suspend, reader_suspend_tab)),
                button(res::str::reader_resume())
                    .enabled(move || available && !self.hold.get())
                    .action(move || self.run(Action::Pause(false)))
                    .id(tab_widget_id!(tab, reader_resume, reader_resume_tab)),
            ))
            .spacing(6.),
            labeled(
                res::str::reader_hold(),
                toggle(self.hold).enabled(available).id(tab_widget_id!(
                    tab,
                    reader_hold,
                    reader_hold_tab
                )),
            ),
            when(
                move || reader,
                move || {
                    column((
                        label(move || {
                            if self.scripts.get() {
                                res::str::reader_media_help().format()
                            } else {
                                res::str::reader_js_note().format()
                            }
                        })
                        .font(Font::Footnote),
                        row((
                            text_field(self.input)
                                .placeholder(res::str::reader_video_hint())
                                .on_submit(move || self.embed())
                                .grow(Dimension::Width)
                                .id(tab_widget_id!(tab, reader_video, reader_video_tab)),
                            button(res::str::reader_embed())
                                .action(move || self.embed())
                                .id(tab_widget_id!(tab, reader_embed, reader_embed_tab)),
                            button(res::str::reader_remove())
                                .enabled(move || !self.video.get().is_empty())
                                .action(move || {
                                    self.input.set(String::new());
                                    self.set_video(String::new());
                                })
                                .id(tab_widget_id!(tab, reader_remove, reader_remove_tab)),
                        ))
                        .spacing(6.),
                        label(res::str::reader_video_note()).font(Font::Footnote),
                    ))
                    .spacing(5.)
                    .align(HAlign::Leading)
                },
            ),
        ))
        .spacing(6.)
        .align(HAlign::Leading)
    }

    fn embed(self) {
        if let Some(id) = article::video_id(&self.input.get_untracked()) {
            self.set_video(id);
        } else {
            self.result.set(res::str::reader_video_invalid().format());
        }
    }

    fn set_video(self, id: String) {
        self.video.set(id);
        if self.mode.get_untracked() == Mode::Manual {
            self.browser.go.notify();
        }
    }

    fn settings(self, renderer: WebRenderer, reader: bool) -> impl Piece {
        let tab = self.tab;
        let zoom = renderer.zoom_support() != Support::Unsupported;
        column((
            row((
                button(res::str::reader_zoom_out())
                    .icon(crate::res::vectors::minus_magnifyingglass.symbol())
                    .icon_only()
                    .enabled(move || zoom && self.zoom.get() > 50)
                    .action(move || self.zoom.update(|v| *v -= 10)),
                button(move || res::str::reader_zoom(self.zoom.get()).format())
                    .enabled(zoom)
                    .action(move || self.zoom.set(100)),
                button(res::str::reader_zoom_in())
                    .icon(crate::res::vectors::plus_magnifyingglass.symbol())
                    .icon_only()
                    .enabled(move || zoom && self.zoom.get() < 200)
                    .action(move || self.zoom.update(|v| *v += 10))
                    .id(tab_widget_id!(tab, reader_zoom_in, reader_zoom_in_tab)),
            ))
            .spacing(6.),
            labeled(
                res::str::reader_desktop(),
                toggle(self.desktop)
                    .enabled(renderer.desktop_mode_support() != Support::Unsupported),
            ),
            labeled(
                res::str::reader_script(),
                toggle(self.scripts)
                    .enabled(renderer.javascript_support() != Support::Unsupported)
                    .id(tab_widget_id!(tab, reader_script, reader_script_tab)),
            ),
            when(
                move || reader,
                move || {
                    column((
                        labeled(
                            res::str::reader_warm(),
                            toggle(self.warm)
                                .enabled(
                                    renderer == WebRenderer::WebView
                                        && user_script_support() != Support::Unsupported,
                                )
                                .id(tab_widget_id!(tab, reader_warm, reader_warm_tab)),
                        ),
                        labeled(
                            res::str::reader_hide(),
                            toggle(self.hide)
                                .enabled(
                                    renderer == WebRenderer::WebView
                                        && content_rules_support() != Support::Unsupported,
                                )
                                .id(tab_widget_id!(tab, reader_hide, reader_hide_tab)),
                        ),
                    ))
                    .spacing(5.)
                },
            ),
        ))
        .spacing(5.)
        .align(HAlign::Leading)
    }
    fn policies(self) -> impl Piece {
        let tab = self.tab;
        column((
            labeled(
                res::str::reader_allow(),
                toggle(self.allow).id(tab_widget_id!(tab, reader_allow, reader_allow_tab)),
            ),
            picker(
                self.messages,
                [
                    (Messages::Main, res::str::reader_main()),
                    (Messages::SameOrigin, res::str::reader_all()),
                    (Messages::None, res::str::reader_none()),
                ],
            )
            .id(tab_widget_id!(tab, reader_messages, reader_messages_tab)),
            label(res::str::reader_policy_help()).font(Font::Footnote),
        ))
        .spacing(7.)
        .align(HAlign::Leading)
    }
    fn cookies(self) -> impl Piece {
        let tab = self.tab;
        column((
            row((
                button(res::str::reader_cookie_set())
                    .action(move || self.run(Action::Cookie(Some(true))))
                    .id(tab_widget_id!(
                        tab,
                        reader_cookie_set,
                        reader_cookie_set_tab
                    )),
                button(res::str::reader_cookie_read())
                    .action(move || self.run(Action::Cookie(None)))
                    .id(tab_widget_id!(
                        tab,
                        reader_cookie_read,
                        reader_cookie_read_tab
                    )),
                button(res::str::reader_cookie_remove())
                    .action(move || self.run(Action::Cookie(Some(false))))
                    .id(tab_widget_id!(
                        tab,
                        reader_cookie_remove,
                        reader_cookie_remove_tab
                    )),
            ))
            .spacing(6.),
            label(res::str::reader_cookie_help()).font(Font::Footnote),
        ))
        .spacing(7.)
        .align(HAlign::Leading)
    }
    fn activity(self, renderer: WebRenderer) -> impl Piece {
        let tab = self.tab;
        column((
            row((
                button(res::str::reader_report())
                    .action(move || self.run(Action::Timing))
                    .id(tab_widget_id!(tab, reader_report, reader_report_tab)),
                button(res::str::reader_history()).action(move || self.run(Action::History)),
                button(res::str::reader_reset()).action(move || {
                    self.events.set(vec![]);
                    self.report.set(String::new());
                    self.result.set(String::new());
                }),
            ))
            .spacing(6.),
            label(move || self.report.get())
                .font(Font::Footnote)
                .id(tab_widget_id!(tab, reader_timing, reader_timing_tab)),
            label(res::str::reader_type(res::str::ReaderType {
                html: capability(renderer.html_support()),
                media: capability(renderer.media_suspension_support()),
                find: capability(renderer.find_support()),
                print: capability(renderer.print_support()),
                pdf: capability(renderer.pdf_support()),
            }))
            .font(Font::Caption),
            label(move || {
                let state = self.scroll.get();
                if state.content_height <= 0. {
                    return String::new();
                }
                res::str::reader_scroll(res::str::ReaderScroll {
                    offset: state.offset.round() as i64,
                    total: (state.content_height - state.viewport_height)
                        .max(0.)
                        .round() as i64,
                })
                .format()
            })
            .font(Font::Caption),
            label(move || self.events.get().join("\n"))
                .font(Font::Footnote)
                .id(tab_widget_id!(tab, reader_events, reader_events_tab)),
        ))
        .spacing(5.)
        .align(HAlign::Leading)
    }
}
