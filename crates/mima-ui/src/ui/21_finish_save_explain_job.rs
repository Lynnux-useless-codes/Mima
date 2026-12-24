impl AppState {
    fn finish_save_explain_job(
        &mut self,
        job_id: u64,
        result: Result<(), String>,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(job) = self.save_explain_job.take() else {
            return;
        };
        if job.id != job_id {
            self.save_explain_job = Some(job);
            return;
        }
        let cancelled = job.cancel.load(Ordering::SeqCst);
        let same_save = self.save_path.as_deref() == Some(job.save_path.as_str());
        let err = result.err();
        match &job.mode {
            SaveExplainMode::Key(key) => {
                if let Some(modal) = self.save_field_modal.as_mut() {
                    if modal.key == *key {
                        modal.loading = false;
                        modal.error = if cancelled {
                            Some("Explanation cancelled".to_string())
                        } else {
                            err.clone()
                        };
                    }
                }
                if cancelled {
                    self.toast(ToastKind::Info, "Explanation cancelled", cx);
                } else if let Some(e) = err {
                    self.toast(
                        ToastKind::Error,
                        format!("Field explanation failed: {e}"),
                        cx,
                    );
                }
            }
            SaveExplainMode::WholeSave => {
                let explained_now = job.done;
                if cancelled {
                    self.toast(
                        ToastKind::Info,
                        "Field explanation cancelled — finished fields were saved",
                        cx,
                    );
                } else if let Some(e) = err {
                    self.toast(
                        ToastKind::Error,
                        format!("Field explanation failed: {e}"),
                        cx,
                    );
                } else {
                    self.toast(
                        ToastKind::Info,
                        format!(
                            "Explained {} field{}",
                            explained_now,
                            if explained_now == 1 { "" } else { "s" }
                        ),
                        cx,
                    );
                }
                if same_save && !cancelled && explained_now > 0 {
                    self.open_save_fields_modal(cx);
                }
            }
        }
        cx.notify();
    }

}
