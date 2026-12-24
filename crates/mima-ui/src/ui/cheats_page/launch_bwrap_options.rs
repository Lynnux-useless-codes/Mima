impl AppState {
    fn render_cheats_bwrap_options(
        &self,
        selected_entry: Option<&CheatGameEntry>,
        bwrap_available: bool,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let bwrap_rows: [(&'static str, &'static str, &'static str); 9] = [
            (
                "writable_home",
                "Writable home (~) — bind the whole home folder read-write",
                "Adds --bind $HOME $HOME inside the sandbox. The game can read and write files anywhere in your home folder (saves, configs, shared mods) instead of only the game folder, Wine prefix, and standard umu caches. Convenient, but it gives the game much more access to your files — leave it off unless a game needs it.",
            ),
            (
                "share_tmp",
                "Share host /tmp — bind host /tmp instead of a private tmpfs",
                "Replaces bubblewrap's private temporary filesystem (--tmpfs /tmp) with a read-write bind of the host /tmp. Use it if a launcher or helper needs to exchange files through /tmp with another program; otherwise keep it off for a clean isolated temp folder.",
            ),
            (
                "x11",
                "X11 socket — bind /tmp/.X11-unix for X11 games",
                "Read-only binds /tmp/.X11-unix so X11 apps (and Wine/Proton games) can connect to your X server and open a window. Needed for almost every game; turn it off only for a pure Wayland setup that should have no X11 access.",
            ),
            (
                "runtime",
                "Wayland / Pulse / D-Bus runtime — bind XDG_RUNTIME_DIR",
                "Binds $XDG_RUNTIME_DIR (usually /run/user/<uid>) into the sandbox. This is where Wayland sockets, PulseAudio/PipeWire audio, and the session D-Bus socket live. Most games need this for audio, display, or controller support.",
            ),
            (
                "unshare_pid",
                "Isolate PID namespace (--unshare-pid)",
                "Gives the game its own PID namespace, so processes inside the sandbox only see themselves and their children, not other programs on your system. Good isolation; disable only if a launcher needs to inspect host processes.",
            ),
            (
                "new_session",
                "Start new session (--new-session)",
                "Passes --new-session to bubblewrap, giving the sandboxed process a fresh session detached from Mima's terminal (no controlling TTY). Prevents the game from reading/writing your terminal; disable if an unusual launcher misbehaves.",
            ),
            (
                "die_with_parent",
                "Die with parent (--die-with-parent)",
                "If Mima exits or crashes, bubblewrap automatically kills the sandboxed game and its children instead of leaving it running in the background. Keep on unless you deliberately want the game to outlive Mima.",
            ),
            (
                "unshare_ipc",
                "Isolate System V IPC (--unshare-ipc)",
                "Gives the sandbox its own System V IPC namespace: separate shared-memory segments, semaphores, and message queues. The game cannot see or attach to IPC objects owned by other programs. Most games work with it on; some older Wine/Proton or multi-process games may need it off.",
            ),
            (
                "unshare_uts",
                "Isolate hostname / UTS (--unshare-uts)",
                "Gives the game its own UTS namespace with a private hostname/domain name, so it cannot see or change the host's hostname. It is mostly harmless extra isolation; rarely needed, but very few games are affected.",
            ),
        ];
        let mut bwrap_opts = gpui::div()
            .id("cheats-bwrap-options")
            .flex()
            .flex_col()
            .gap(px(2.))
            .w_full()
            .p_2()
            .rounded_md()
            .bg(rgb(surface_alt()))
            .border_1()
            .border_color(rgb(border()))
            .child(
                gpui::div()
                    .px_1()
                    .pb_1()
                    .text_xs()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(if bwrap_available {
                        text_faint()
                    } else {
                        red()
                    }))
                    .child(if bwrap_available {
                        "BUBBLEWRAP OPTIONS"
                    } else {
                        "BUBBLEWRAP OPTIONS (disabled: Bubblewrap not found)"
                    }),
            );
        for (key, label, tip) in bwrap_rows {
            let active = match key {
                "writable_home" => selected_entry.map(|e| e.bw_writable_home)
                    .unwrap_or(false),
                "share_tmp" => selected_entry.map(|e| e.bw_share_tmp)
                    .unwrap_or(false),
                "x11" => selected_entry.map(|e| e.bw_x11).unwrap_or(true),
                "runtime" => selected_entry.map(|e| e.bw_runtime)
                    .unwrap_or(true),
                "unshare_pid" => selected_entry.map(|e| e.bw_unshare_pid)
                    .unwrap_or(true),
                "new_session" => selected_entry.map(|e| e.bw_new_session)
                    .unwrap_or(true),
                "die_with_parent" => selected_entry.map(|e| e.bw_die_with_parent)
                    .unwrap_or(true),
                "unshare_ipc" => selected_entry.map(|e| e.bw_unshare_ipc)
                    .unwrap_or(false),
                "unshare_uts" => selected_entry.map(|e| e.bw_unshare_uts)
                    .unwrap_or(false),
                _ => false,
            };
            bwrap_opts = bwrap_opts.child(
                gpui::div()
                    .id(gpui::SharedString::new(format!(
                        "cheats-bwrap-option:{key}"
                    )))
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .px_2()
                    .py(px(6.))
                    .rounded_sm()
                    .bg(rgb(surface_alt()))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(surface())))
                    .on_click(cx.listener(
                        move |state: &mut Self,
                              _ev: &gpui::ClickEvent,
                              _w,
                              cx| {
                            state.toggle_cheat_bwrap_option(key, cx);
                        },
                    ))
                    .tooltip(move |_w, cx| {
                        let text = tip.to_string();
                        cx.new(move |_| CheatTooltip { text }).into()
                    })
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(18.))
                            .h(px(18.))
                            .flex_shrink_0()
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(if active {
                                accent()
                            } else {
                                border()
                            }))
                            .bg(rgb(if active { accent() } else { surface() }))
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(if active { 0xFFFFFF } else { text_faint() }))
                            .child(if active { "✓" } else { "" }),
                    )
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(if active {
                                text_primary()
                            } else {
                                text_secondary()
                            }))
                            .child(label),
                    ),
            );
        }
        bwrap_opts
    }
}
