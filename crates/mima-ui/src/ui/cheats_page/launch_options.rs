impl AppState {
    fn render_cheats_launch_options(
        &self,
        selected_path: &str,
        name: &str,
        selected_entry: Option<&CheatGameEntry>,
        selected_exe: Option<&str>,
        selected_locale: Option<&str>,
        bwrap_available: bool,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let online = selected_entry.map(|e| e.online).unwrap_or(false);
        let raw = selected_entry.map(|e| e.raw).unwrap_or(false);
        let use_own_prefix = selected_entry
            .map(|e| e.use_own_prefix)
            .unwrap_or(false);
        let mut children: Vec<gpui::AnyElement> = Vec::new();
        children.push(
            self.render_cheats_exe_selector(selected_exe, cx)
                .into_any_element(),
        );
        children.push(
            self.render_cheats_locale_selector(selected_locale, cx)
                .into_any_element(),
        );
        children.push(
            self.render_cheats_prefix_selector(selected_path, name, use_own_prefix, cx)
                .into_any_element(),
        );
        children.extend(self.render_cheats_sandbox_toggles(
            online,
            raw,
            bwrap_available,
            cx,
        ));
        children.push(
            self.render_cheats_bwrap_options(selected_entry, bwrap_available, cx)
                .into_any_element(),
        );
        children.push(
            gpui::div()
                .text_xs()
                .text_color(rgb(text_faint()))
                .child(".exe runs through umu-run + Proton; .sh/.py/native launchers run directly. Writes log to ~/Games/Prefix/latest.log. Raw mode above ignores bubblewrap options.")
                .into_any_element(),
        );
        children
    }
}
