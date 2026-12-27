//! Keep the window alive during writes and invalidate data after a restore.
use super::*;

#[derive(Default)]
pub(super) struct Jobs {
    write_submitted: bool,
    pub terminated: Option<(std::time::Instant, u64)>,
}

impl Harbor {
    pub(super) fn start_server_job(&mut self, spec: JobSpec) -> bool {
        if self.switch_blocked()
            || self.session.has_pending_jobs()
            || self.session.stale
            || (spec.is_restore() && !self.can_write())
        {
            return false;
        }
        self.session.start_job(spec)
    }

    pub(super) fn write_submitted(&mut self) {
        self.jobs.write_submitted = true;
    }

    pub(super) fn switch_blocked(&self) -> bool {
        (self.restoring() && self.session.has_pending_jobs())
            || self.jobs.write_submitted
            || self
                .session
                .console
                .as_ref()
                .is_some_and(|job| job.running())
            || self.session.host_busy()
    }

    pub(super) fn restoring(&self) -> bool {
        self.session.restore_blocks_writes()
    }

    pub(super) fn protect_close(&mut self, ctx: &egui::Context) {
        let native = ctx.input(|i| i.viewport().close_requested());
        let quit = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Q));
        if !native && !quit {
            return;
        }
        if self.updates.installing() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.message =
                "Probíhá instalace aktualizace. Harbor zůstane otevřený, dokud neskončí.".into();
        } else if self.switch_blocked() || self.session.has_pending_jobs() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.message = "Probíhá operace. Harbor zůstane otevřený, aby nedošlo k přerušení zápisu. Po dokončení okno zavřete znovu.".into();
        } else if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn tick(&mut self) {
        let restoring = self.restoring();
        self.session.tick(self.settings.refresh_seconds);
        let update_busy = self.updates.busy;
        self.updates.poll();
        if update_busy && !self.updates.busy {
            self.message = self.updates.message.clone();
        }
        if !self.session.worker.busy {
            self.jobs.write_submitted = false;
        }
        if restoring && !self.restoring() {
            self.invalidate_after_restore();
        }
        if let Some((submitted, id)) = self.jobs.terminated {
            if self.session.error.is_some()
                || self.session.stale
                || self.scope_generation != self.session.worker.generation()
            {
                self.jobs.terminated = None;
            } else if self.session.last_refresh > submitted {
                self.jobs.terminated = None;
                if self
                    .session
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| !s.processes.iter().any(|p| p.id == id))
                {
                    self.message =
                        format!("Spojení #{id} bylo ukončeno. V novém snímku už není aktivní.");
                    if self.selected_trx == Some(id) {
                        self.selected_trx = None;
                    }
                    self.workspace.incident_index = 0;
                    self.workspace.show_gaps = false;
                }
            }
        }
    }

    pub(super) fn invalidate_after_restore(&mut self) {
        // Session invalidates its database caches and marks the snapshot
        // stale even for cancelled restores. Drop the UI state tied to them.
        self.selected_table = None;
        self.selected_db = None;
        self.confirmation = None;
        self.ask = None;
        self.restore_open = false;
        self.loaded_health = None;
        self.locks_requested = None;
        self.loaded_performance = None;
        self.loaded_replication = None;
        self.session.console = None;
        self.selected_account = None;
        self.selected_stat = None;
        self.selected_binlog = None;
        self.selected_finding = None;
        self.selected_diff = None;
        self.selected_trx = None;
        self.selected_process = None;
        self.drop_account_drafts();
        self.draft = None;
        self.backup_selection.clear();
        if let Some(error) = &self.session.error {
            self.message = error.clone();
        }
    }
}
