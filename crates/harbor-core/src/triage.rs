//! Incident triage of one refresh. No SQL text, server errors or credentials
//! are copied into the summary. Deep diagnostics remain on-demand.
use crate::{safe_text, Galera, ReplicaChannel, Severity, Snapshot};
use std::{collections::HashSet, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncidentTarget {
    Processes,
    Locks,
    Performance,
    Replication,
    Service,
    Health,
}

impl IncidentTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Processes => "Procesy",
            Self::Locks => "Zámky",
            Self::Performance => "Výkon",
            Self::Replication => "Replikace",
            Self::Service => "Služba",
            Self::Health => "Kontrola zdraví",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incident {
    pub severity: Severity,
    pub title: String,
    pub evidence: String,
    pub next_step: String,
    pub target: IncidentTarget,
    /// Navigation hint only, never a verified target for KILL.
    pub thread: Option<u64>,
    /// Raw replication channel key; Some("") is the default channel.
    pub channel: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Triage {
    /// Critical first. Empty means no rules fired, not that all checks ran.
    pub findings: Vec<Incident>,
    pub gaps: Vec<String>,
    /// Visible Query/Execute sessions, including waiters; the monitor is excluded.
    pub active: usize,
    pub blocked: usize,
    pub slow: usize,
    /// Global Threads_connected / max_connections, in percent.
    pub utilization: Option<f64>,
    /// Global, including the monitor.
    pub threads_running: Option<u64>,
    /// Server's Slow_queries counter delta, not the number of current long queries.
    pub slow_per_min: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counters {
    pub source: u64,
    pub uptime: u64,
    pub since_flush: Option<u64>,
    pub slow: Option<u64>,
    pub rejected: Option<u64>,
    pub aborted: Option<u64>,
    pub deadlocks: Option<u64>,
}

#[derive(Clone, Default)]
pub(crate) struct Signals {
    pub counters: Counters,
    pub running: Option<u64>,
    pub row_waits: Option<u64>,
    /// (waiter, seconds waiting, blocker); one waiter may have many blockers.
    pub waits: Vec<(u64, u64, u64)>,
    /// (thread, seconds since BEGIN, rows modified).
    pub oldest: Option<(u64, u64, u64)>,
    pub channels: Vec<ReplicaChannel>,
    pub galera: Option<Galera>,
    pub gaps: Vec<String>,
}

impl Triage {
    pub(crate) fn unavailable(reason: &str) -> Self {
        Self {
            gaps: vec![reason.into()],
            ..Self::default()
        }
    }

    pub(crate) fn assess(
        s: &Snapshot,
        signals: &Signals,
        previous: Option<(Instant, Counters)>,
        now: Instant,
    ) -> Self {
        use IncidentTarget::*;
        use Severity::*;
        let mut report = Self {
            threads_running: signals.running,
            gaps: signals.gaps.clone(),
            ..Self::default()
        };
        if s.max_connections > 0 {
            let pct = s.connections as f64 * 100.0 / s.max_connections as f64;
            report.utilization = Some(pct);
            if pct >= 85.0 {
                report.add(if pct >= 95.0 { Critical } else { Warning }, Processes, None,
                    "Docházejí volná spojení",
                    format!("{} / {} ({pct:.1} %), zbývá {}.", s.connections, s.max_connections, s.max_connections.saturating_sub(s.connections)),
                    "Porovnejte účty a spící relace s limity poolů. Před zvýšením max_connections ověřte rezervu RAM.");
            }
        } else {
            report.gaps.push("Neznámý limit max_connections.".into());
        }
        report.replication(&signals.channels, signals.galera.as_ref());
        report.sessions(s, signals);
        report.rates(signals.counters, previous, now);
        report.findings.sort_by_key(|f| f.severity);
        report
    }

    fn add(
        &mut self,
        severity: Severity,
        target: IncidentTarget,
        thread: Option<u64>,
        title: &str,
        evidence: String,
        next_step: &str,
    ) -> &mut Incident {
        self.findings.push(Incident {
            severity,
            title: title.into(),
            evidence,
            next_step: next_step.into(),
            target,
            thread,
            channel: None,
        });
        self.findings.last_mut().expect("just pushed")
    }

    fn sessions(&mut self, s: &Snapshot, signals: &Signals) {
        use IncidentTarget::*;
        use Severity::*;
        let mut blocked = HashSet::new();
        let mut longest = None;
        let mut lock = None;
        for &(waiter, seconds, blocker) in &signals.waits {
            blocked.insert(waiter);
            if lock.is_none_or(|(_, age, _)| age < seconds) {
                lock = Some((waiter, seconds, Some(blocker)));
            }
        }
        let mut slow_unblocked = 0;
        for p in &s.processes {
            if p.id == s.source || !matches!(p.command.as_str(), "Query" | "Execute") {
                continue;
            }
            self.active += 1;
            self.slow += usize::from(p.seconds >= 30);
            // TIME is the age of the current process state, not a row-lock timer.
            // Prefer InnoDB's actual wait age when both observations exist.
            let state = p.state.to_ascii_lowercase();
            if (matches!(state.as_str(), "locked" | "lock wait" | "user lock")
                || (state.starts_with("waiting for ")
                    && state.split_whitespace().any(|word| word == "lock")))
                && blocked.insert(p.id)
                && lock.is_none_or(|(_, age, _)| age < p.seconds)
            {
                lock = Some((p.id, p.seconds, None));
            }
            if p.seconds >= 30 && !blocked.contains(&p.id) {
                slow_unblocked += 1;
                if longest.is_none_or(|(_, age)| age < p.seconds) {
                    longest = Some((p.id, p.seconds));
                }
            }
        }
        self.blocked = blocked.len();
        if let Some((id, seconds, blocker)) = lock {
            let named_lock = blocker.is_none()
                && s.processes
                    .iter()
                    .any(|p| p.id == id && p.state.eq_ignore_ascii_case("User lock"));
            let mut detail = blocker.map_or_else(String::new, |id| format!(" Blokuje #{id}."));
            let root = blocker.and_then(|thread| root_of(thread, &signals.waits));
            if let Some(root) = root.filter(|&thread| Some(thread) != blocker) {
                detail.push_str(&format!(" Kořen #{root}."));
            }
            self.add(
                if seconds >= 30 || self.blocked >= 5 { Critical } else { Warning },
                if named_lock { Processes } else { Locks },
                root.or(blocker).or(Some(id)), "Čekání na zámek",
                format!("Čeká {} relací; nejdéle #{id} ({seconds} s).{detail}", self.blocked),
                if named_lock {
                    "Ověřte vlastníka pojmenovaného zámku pomocí IS_USED_LOCK. COMMIT neuvolní zámek GET_LOCK."
                } else {
                    "Najděte kořenového blokátora a ověřte vlastníka transakce. Požádejte jej o COMMIT nebo ROLLBACK."
                },
            );
        }
        match signals.row_waits {
            None => self.gaps.push("Počet čekání InnoDB není dostupný.".into()),
            Some(n) if n > 0 && signals.waits.is_empty() => {
                self.add(
                    Warning,
                    Locks,
                    None,
                    "InnoDB hlásí čekání",
                    format!("Innodb_row_lock_current_waits = {n}; bez potvrzeného blokátora."),
                    "Obnovte zámky. Čekání mohlo skončit nebo chybí právo PROCESS.",
                );
            }
            _ => (),
        }
        if let Some((id, seconds, modified)) = signals.oldest {
            let idle = s
                .processes
                .iter()
                .any(|p| p.id == id && p.command == "Sleep");
            if seconds >= 60 {
                self.add(if idle && modified > 0 { Warning } else { Info }, Locks, Some(id),
                    if idle { "Nečinná otevřená transakce" } else { "Dlouhá transakce" },
                    format!("#{id} otevřena {seconds} s, změněných řádků: {modified}."),
                    "Ověřte zámky a hranice transakce v aplikaci. I spící relace může blokovat zápisy a čištění historie.");
            }
        }
        if let Some((id, seconds)) = longest {
            self.add(if seconds >= 300 { Critical } else { Warning }, Processes, Some(id),
                "Dlouho běžící dotaz",
                format!("Bez zjištěného zámku ≥ 30 s: {slow_unblocked}; nejdéle #{id} ({seconds} s)."),
                "Ověřte stav relace a zda jde o plánovanou úlohu. Ve Výkonu porovnejte plán a počty čtených řádků.");
        }
    }

    fn rates(&mut self, c: Counters, previous: Option<(Instant, Counters)>, now: Instant) {
        use IncidentTarget::*;
        use Severity::*;
        if self.threads_running.is_none() {
            self.gaps.push("Threads_running není dostupné.".into());
        }
        if c.rejected.is_none() || c.aborted.is_none() || c.deadlocks.is_none() {
            self.gaps
                .push("Neúplné čítače chyb spojení nebo deadlocků.".into());
        }
        if c.since_flush.is_none() {
            self.gaps
                .push("Bez Uptime_since_flush_status nelze vyloučit reset čítačů.".into());
        }
        if let Some((_, old)) = previous.filter(|(_, old)| old.uptime > c.uptime) {
            self.add(Warning, Service, None, "Pokles doby běhu",
                format!("Uptime {} → {} s.", old.uptime, c.uptime),
                "Ověřte restart nebo změnu uzlu a důvod v chybovém logu. Zkontrolujte obnovu InnoDB a replikaci.");
        } else if c.uptime < 300 {
            self.add(
                Info,
                Service,
                None,
                "Nedávný start serveru",
                format!("Uptime {} s; cache se může zahřívat.", c.uptime),
                "Ověřte plánovaný start v logu a sledujte vývoj latence.",
            );
        }
        let Some((at, old)) = previous.filter(|(at, old)| {
            old.source == c.source
                && old.uptime <= c.uptime
                && same_flush_interval(*old, c)
                && now.saturating_duration_since(*at).as_millis() >= 500
        }) else {
            self.gaps
                .push("Pro přírůstky čítačů jsou potřeba dva srovnatelné snímky.".into());
            return;
        };
        let secs = now.duration_since(at).as_secs_f64();
        let delta = |new: Option<u64>, old: Option<u64>| new?.checked_sub(old?);
        if let Some(n) = delta(c.slow, old.slow) {
            self.slow_per_min = Some(n as f64 * 60.0 / secs);
            if n > 0 {
                self.add(if n >= 3 && n as f64 * 60.0 >= 5.0 * secs { Warning } else { Info },
                    Performance, None, "Přibyly pomalé dotazy",
                    format!("Slow_queries +{n} za {secs:.1} s."),
                    "Porovnejte nejdražší dotazy a long_query_time. Prověřte indexy, počet čtených řádků a čekání na zámky.");
            }
        } else {
            self.gaps
                .push("Slow_queries chybí nebo se čítač vynuloval.".into());
        }
        if let Some(n) = delta(c.rejected, old.rejected).filter(|&n| n > 0) {
            self.add(
                Critical,
                Processes,
                None,
                "Server odmítl spojení kvůli limitu",
                format!("Connection_errors_max_connections +{n} za {secs:.1} s."),
                "Zkontrolujte špičky poolů a spící relace. Omezte opakované pokusy klientů.",
            );
        } else if let Some(n) = delta(c.aborted, old.aborted).filter(|&n| n >= 3) {
            self.add(
                Warning,
                Health,
                None,
                "Neúspěšné pokusy o spojení",
                format!("Aborted_connects +{n} za {secs:.1} s."),
                "Porovnejte časy chyb přihlášení v logu s nasazením klientů a výpadky sítě.",
            );
        }
        if let Some(n) = delta(c.deadlocks, old.deadlocks).filter(|&n| n > 0) {
            self.add(Warning, Locks, None, "InnoDB řešilo deadlock",
                format!("Innodb_deadlocks +{n} za {secs:.1} s."),
                "Zkontrolujte LATEST DETECTED DEADLOCK ve SHOW ENGINE INNODB STATUS a pořadí zápisů v transakcích.");
        }
    }

    pub(crate) fn replication(&mut self, channels: &[ReplicaChannel], galera: Option<&Galera>) {
        use IncidentTarget::Replication;
        use Severity::*;
        for channel in channels {
            let name = safe_text(&channel.label());
            let io = safe_text(&channel.io_running);
            let sql = safe_text(&channel.sql_running);
            if io.is_empty() || sql.is_empty() {
                self.gaps
                    .push(format!("Kanál {name}: chybí stav vláken replikace."));
            } else if !channel.healthy() {
                self.add(Critical, Replication, None, "Replikace neběží",
                    format!("Kanál {name}: I/O {io}, SQL {sql}."),
                    "Ověřte plánovanou odstávku, poslední chyby I/O a SQL a dostupnost zdroje. Nepřeskakujte transakce naslepo.")
                    .channel = Some(channel.name.clone());
            } else if let Some(seconds) = channel.seconds_behind {
                if seconds >= 60 {
                    self.add(if seconds >= 300 { Critical } else { Warning }, Replication, None,
                        "Replika se zpožďuje", format!("Kanál {name}: zpoždění {seconds} s."),
                        "Ověřte plánované zpoždění, růst relay logu, zatížení disku a velké transakce na zdroji.")
                        .channel = Some(channel.name.clone());
                }
            } else {
                self.gaps
                    .push(format!("Kanál {name}: zpoždění repliky není známé."));
            }
        }
        if let Some(g) = galera {
            if g.cluster_status.is_empty() {
                self.gaps.push("Chybí stav komponenty Galery.".into());
            } else if g.cluster_status != "Primary" || !g.connected || !g.ready {
                self.add(
                    Critical,
                    Replication,
                    None,
                    "Uzel Galery není připraven",
                    format!(
                        "Komponenta {}, wsrep_connected={}, wsrep_ready={}.",
                        safe_text(&g.cluster_status),
                        g.connected,
                        g.ready
                    ),
                    "Ověřte kvórum, dostupnost ostatních uzlů a log WSREP před směrováním zápisů.",
                );
            } else if g.local_state.is_empty() {
                self.gaps.push("Chybí stav synchronizace Galery.".into());
            } else if g.local_state != "Synced" {
                self.add(
                    Warning,
                    Replication,
                    None,
                    "Uzel Galery není synchronizovaný",
                    format!("Stav uzlu: {}.", safe_text(&g.local_state)),
                    "Zkontrolujte postup synchronizace IST/SST a log WSREP.",
                );
            }
            if g.flow_control_paused > 0.1 {
                self.add(
                    Warning,
                    Replication,
                    None,
                    "Galera brzdí zápisy (flow control)",
                    format!(
                        "Řízení toku pozastavilo zápisy {:.1} % času.",
                        g.flow_control_paused * 100.0
                    ),
                    "Na uzlu s rostoucí frontou příjmu prověřte disk a rychlost aplikování změn.",
                );
            }
        }
    }
}

fn same_flush_interval(old: Counters, new: Counters) -> bool {
    match (old.since_flush, new.since_flush) {
        (Some(a), Some(b)) if a <= b => {
            let old_reset = old.uptime.saturating_sub(a);
            let new_reset = new.uptime.saturating_sub(b);
            old_reset.abs_diff(new_reset) <= 2
        }
        _ => false,
    }
}

/// Follow only the observed waiter's chain, not an unrelated root from a
/// different lock conflict. Cycles and multiple blockers can coexist.
fn root_of(blocker: u64, waits: &[(u64, u64, u64)]) -> Option<u64> {
    let mut todo = vec![blocker];
    let mut seen = HashSet::new();
    while let Some(id) = todo.pop() {
        if seen.insert(id) {
            let before = todo.len();
            todo.extend(waits.iter().filter(|w| w.0 == id).map(|w| w.2));
            if before == todo.len() {
                return Some(id);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Process;
    use std::time::Duration;

    fn metrics() -> Signals {
        Signals {
            running: Some(1),
            row_waits: Some(0),
            counters: Counters {
                source: 99,
                uptime: 42_000,
                since_flush: Some(1000),
                slow: Some(900),
                rejected: Some(100),
                aborted: Some(101),
                deadlocks: Some(5),
            },
            ..Default::default()
        }
    }

    fn refresh(s: &Snapshot, metrics: &Signals, old: Counters) -> Triage {
        let at = Instant::now();
        Triage::assess(s, metrics, Some((at, old)), at + Duration::from_secs(10))
    }

    #[test]
    fn saturation_thresholds_and_unknown_limit() {
        let m = metrics();
        for (used, severity) in [
            (84, None),
            (85, Some(Severity::Warning)),
            (95, Some(Severity::Critical)),
            (101, Some(Severity::Critical)),
        ] {
            let s = Snapshot {
                connections: used,
                max_connections: 100,
                ..Default::default()
            };
            let report = refresh(&s, &m, m.counters);
            assert_eq!(report.utilization, Some(used as f64));
            assert_eq!(report.findings.first().map(|f| f.severity), severity);
            assert!(report.gaps.is_empty());
        }
        let report = refresh(&Snapshot::default(), &m, m.counters);
        assert!(report.utilization.is_none());
        assert!(report
            .gaps
            .iter()
            .any(|gap| gap.contains("max_connections")));
    }

    #[test]
    fn counts_distinct_waiters_and_targets_their_root_without_echoing_sql() {
        let process = |id, cmd: &str, seconds, state: &str| Process {
            id,
            query_id: id,
            command: cmd.into(),
            seconds,
            state: state.into(),
            user: "app".into(),
            database: "orders".into(),
            host: "app".into(),
            query: "SELECT 'private literal'".into(),
        };
        let s = Snapshot {
            source: 99,
            max_connections: 100,
            connections: 7,
            processes: vec![
                process(1, "Sleep", 300, ""),
                process(2, "Query", 42, "Updating"),
                process(3, "Query", 45, "Waiting for table metadata lock"),
                process(4, "Query", 9, "Waiting for table metadata lock"),
                process(5, "Execute", 38, "Sending data"),
                process(6, "Binlog Dump", 9000, "Waiting for more updates"),
                process(99, "Query", 300, "Executing"),
            ],
            ..Default::default()
        };
        let m = Signals {
            waits: vec![(3, 41, 2), (2, 7, 1), (3, 41, 2)],
            row_waits: Some(2),
            oldest: Some((1, 400, 100)),
            ..metrics()
        };
        let t = refresh(&s, &m, m.counters);
        assert_eq!((t.active, t.blocked, t.slow), (4, 3, 3));
        assert_eq!(t.findings[0].severity, Severity::Critical);
        assert_eq!(t.findings[0].target, IncidentTarget::Locks);
        assert_eq!(t.findings[0].thread, Some(1));
        assert!(t.findings[0].evidence.contains("41 s"));
        assert!(t.findings.iter().any(|f| f.thread == Some(5)));
        assert!(!format!("{t:?}").contains("private literal"));
        assert_eq!(root_of(1, &[(1, 2, 2), (2, 1, 1)]), None);
    }

    #[test]
    fn counters_are_interval_scoped_and_ranked_not_lifetime_alarms() {
        let s = Snapshot {
            max_connections: 100,
            ..Default::default()
        };
        let mut m = metrics();
        let old = m.counters;
        let baseline = refresh(&s, &m, old);
        assert_eq!(baseline.slow_per_min, Some(0.0));
        assert!(baseline.findings.is_empty());
        m.counters.slow = Some(903);
        m.counters.deadlocks = Some(6);
        m.counters.rejected = Some(102);
        let t = refresh(&s, &m, old);
        assert_eq!(t.slow_per_min, Some(18.0));
        assert_eq!(t.findings[0].severity, Severity::Critical);
        assert!(t.findings[0].evidence.contains("+2 za 10.0 s"));
        assert!(t
            .findings
            .iter()
            .any(|f| f.target == IncidentTarget::Performance));
        assert!(t.findings.iter().any(|f| f.target == IncidentTarget::Locks));
        assert!(t
            .findings
            .iter()
            .all(|f| !f.next_step.is_empty() && !f.target.label().is_empty()));
    }

    #[test]
    fn gaps_survive_missing_values_and_restarts_do_not_spike_rates() {
        let s = Snapshot {
            max_connections: 100,
            ..Default::default()
        };
        let old = metrics().counters;
        let mut m = metrics();
        m.counters.slow = Some(999);
        for c in [
            Counters { source: 5, ..old },
            Counters {
                since_flush: Some(1200),
                ..old
            },
            Counters {
                slow: Some(1000),
                ..old
            },
            Counters { slow: None, ..old },
        ] {
            let t = refresh(&s, &m, c);
            assert!(t.slow_per_min.is_none());
            assert!(t.findings.is_empty() && !t.gaps.is_empty());
        }
        m.counters.uptime = 3;
        m.counters.source = 10;
        m.running = None;
        m.row_waits = None;
        let restarted = refresh(&s, &m, old);
        assert_eq!(restarted.findings[0].target, IncidentTarget::Service);
        assert!(restarted.slow_per_min.is_none() && restarted.threads_running.is_none());
        assert!(restarted.gaps.iter().any(|gap| gap.contains("InnoDB")));
        assert!(Triage::assess(&s, &m, None, Instant::now())
            .slow_per_min
            .is_none());
        let mut first = metrics();
        first.counters.uptime = 600;
        first.counters.since_flush = Some(2);
        first.counters.slow = Some(3);
        let mut second = metrics();
        second.counters.uptime = 610;
        second.counters.since_flush = Some(8);
        second.counters.slow = Some(4);
        let at = Instant::now();
        let shifted = Triage::assess(
            &s,
            &second,
            Some((at, first.counters)),
            at + Duration::from_secs(10),
        );
        assert!(shifted.slow_per_min.is_none());
        assert!(shifted
            .gaps
            .iter()
            .any(|gap| gap.contains("dva srovnatelné snímky")));
    }

    #[test]
    fn replication_distinguishes_unknown_lag_from_a_stopped_channel() {
        let channel = |io: &str, seconds_behind| ReplicaChannel {
            name: "east\u{1b}".into(),
            io_running: io.into(),
            sql_running: "Yes".into(),
            seconds_behind,
            last_sql_error: "private SQL".into(),
            ..Default::default()
        };
        let mut t = Triage::default();
        t.replication(&[channel("Yes", None), channel("", None)], None);
        assert!(t.findings.is_empty());
        assert_eq!(t.gaps.len(), 2);
        t.replication(
            &[
                channel("No", None),
                channel("Yes", Some(80)),
                channel("Yes", Some(300)),
            ],
            Some(&Galera {
                cluster_status: "Primary".into(),
                connected: true,
                ready: false,
                ..Default::default()
            }),
        );
        assert_eq!(
            t.findings.iter().map(|f| f.severity).collect::<Vec<_>>(),
            vec![
                Severity::Critical,
                Severity::Warning,
                Severity::Critical,
                Severity::Critical
            ]
        );
        assert!(t.findings.iter().all(|f| !f.evidence.contains('\u{1b}')));
        assert_eq!(t.findings[0].channel.as_deref(), Some("east\u{1b}"));
        assert_eq!(t.findings[1].channel.as_deref(), Some("east\u{1b}"));
        assert!(t.findings[3].channel.is_none());
        assert!(!format!("{t:?}").contains("private SQL"));
    }
}
