use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, OnceLock},
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::execution::{ExecCommand, ExecInput, ExecSink};

#[path = "group_handoff.rs"]
mod handoff;

const MAX_ID: usize = 256;

#[derive(Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Member {
    id: String,
    config_revision: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Admission {
    group_id: String,
    request_id: String,
    client_send_id: Option<String>,
    user_seq: Option<u64>,
    visibility_seq: Option<u64>,
    roster_revision: Value,
    members: Vec<Member>,
    speaker_id: Option<String>,
    mentioned_ids: Vec<String>,
    owner_id: Option<String>,
    parallel: bool,
    reactions_enabled: bool,
    #[serde(default)]
    external_owner: bool,
    #[serde(default)]
    awaiting_decision: bool,
    #[serde(default)]
    private_notice: bool,
    notice_seq: Option<i64>,
    max_rounds: u64,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DelegationWake {
    member: String,
    execution: String,
    work: String,
    claim_seq: Option<i64>,
    event_seq: i64,
}

#[derive(Clone)]
struct Candidate {
    member: String,
    source: &'static str,
    mode: &'static str,
    forced: bool,
}

enum Routing {
    Unplanned,
    Waiting,
    Ready(Option<Vec<String>>),
    Failed,
}

struct Request {
    admission: Admission,
    members: Arc<[Member]>,
    ordinal: u64,
    wave: u64,
    trigger: Option<u64>,
    visibility: u64,
    last_message: Option<(u64, String)>,
    author: Option<String>,
    rounds: u64,
    counted_wave: Option<u64>,
    serial_failed: bool,
    started: u64,
    success: u64,
    failures: u64,
    user_skipped: u64,
    capped: bool,
    stopped: bool,
    speaker_pending: bool,
    mentions: VecDeque<String>,
    planned: HashSet<String>,
    resume_from: HashMap<String, String>,
    handoffs: handoff::Handoffs,
    routing: Routing,
}

impl Request {
    fn new(admission: Admission, members: Arc<[Member]>, ordinal: u64) -> Self {
        Self {
            ordinal,
            wave: 1,
            trigger: admission.user_seq,
            visibility: admission
                .visibility_seq
                .unwrap_or_default()
                .max(admission.user_seq.unwrap_or_default()),
            last_message: None,
            author: None,
            rounds: 0,
            counted_wave: None,
            serial_failed: false,
            started: 0,
            success: 0,
            failures: 0,
            user_skipped: 0,
            capped: false,
            stopped: false,
            speaker_pending: admission.speaker_id.is_some(),
            mentions: admission.mentioned_ids.iter().cloned().collect(),
            planned: HashSet::new(),
            resume_from: HashMap::new(),
            handoffs: Default::default(),
            routing: Routing::Unplanned,
            admission,
            members,
        }
    }

    fn has_member(&self, id: &str) -> bool {
        self.members.iter().any(|member| member.id == id)
    }

    fn eligible(&self, id: &str) -> bool {
        !self.planned.contains(id) && self.has_member(id)
            && (self.author.as_deref() != Some(id) || self.handoffs.assigned.contains_key(id) || self.resume_from.contains_key(id))
    }

    fn new_wave(&mut self) -> bool {
        let Some((seq, author)) = self.last_message.take() else {
            return false;
        };
        if !self.admission.reactions_enabled || self.trigger.is_some_and(|previous| previous >= seq)
        {
            return false;
        }
        self.wave += 1;
        self.trigger = Some(seq);
        self.visibility = self.visibility.max(seq);
        self.author = Some(author);
        self.resume_from.clear();
        self.handoffs.assigned.clear();
        self.routing = Routing::Unplanned;
        self.planned.clear();
        true
    }

    fn candidate(&mut self, busy: &HashSet<String>, owner_barrier: bool) -> Option<Candidate> {
        if self.stopped
            || self.serial_failed
            || ((!self.admission.parallel
                || (!self.admission.reactions_enabled && !self.admission.external_owner))
                && !busy.is_empty())
        {
            return None;
        }
        let mode = if self.admission.reactions_enabled || self.admission.external_owner {
            "reaction"
        } else {
            "ordinary"
        };
        if self.speaker_pending {
            let speaker = self.admission.speaker_id.as_ref()?;
            if busy.contains(speaker) {
                return None;
            }
            return Some(Candidate {
                member: speaker.clone(),
                source: "speaker",
                mode,
                forced: !self.admission.private_notice,
            });
        }
        if self.admission.private_notice {return None;}
        let owner = self.admission.owner_id.as_deref();
        if self.admission.reactions_enabled
            && self.trigger.is_some()
            && matches!(self.routing, Routing::Unplanned)
        {
            match owner {
                None => self.routing = Routing::Ready(None),
                Some(owner) if !self.has_member(owner) => self.routing = Routing::Failed,
                Some(owner) => {
                    let forced = self.mentions.iter().any(|id| id == owner);
                    if !busy.contains(owner)
                        && (!owner_barrier || forced)
                        && ((forced && self.admission.parallel) || self.can_count())
                    {
                        return Some(Candidate {
                            member: owner.to_owned(),
                            source: "reaction",
                            mode: "owner",
                            forced,
                        });
                    }
                    if !self.can_count() && !(forced && self.admission.parallel) {
                        self.capped = true;
                        self.routing = Routing::Ready(Some(Vec::new()));
                    }
                }
            }
        }
        if matches!(self.routing, Routing::Failed) {
            return None;
        }
        self.mentions
            .retain(|id| !self.planned.contains(id) && self.author.as_ref() != Some(id));
        if self.admission.reactions_enabled && !self.admission.parallel && !self.can_count() {
            self.capped = true;
            return None;
        }
        if let Some(id) = self.mentions.iter().find(|id| {
            !busy.contains(*id)
                && (Some(id.as_str()) != owner
                    || !self.admission.reactions_enabled
                    || !matches!(self.routing, Routing::Unplanned | Routing::Waiting))
        }) {
            return Some(Candidate {
                member: id.clone(),
                source: "mention",
                mode: "reaction",
                forced: true,
            });
        }
        if !self.admission.reactions_enabled || self.trigger.is_none() {
            return None;
        }
        let Routing::Ready(allowed) = &self.routing else {
            return None;
        };
        let ids: Vec<&str> = match allowed {
            Some(ids) => ids.iter().map(String::as_str).collect(),
            None => self
                .members
                .iter()
                .map(|member| member.id.as_str())
                .collect(),
        };
        let member = ids
            .into_iter()
            .find(|id| !busy.contains(*id) && self.eligible(id))?;
        if !self.can_count() {
            self.capped = true;
            return None;
        }
        Some(Candidate {
            member: member.to_owned(),
            source: "reaction",
            mode: "reaction",
            forced: false,
        })
    }

    fn can_count(&self) -> bool {
        self.rounds < self.admission.max_rounds
            || (!self.admission.parallel && self.counted_wave == Some(self.wave))
    }

    fn charge(&mut self, candidate: &Candidate) {
        if candidate.source == "speaker" || !self.admission.reactions_enabled {
            return;
        }
        if self.admission.parallel {
            if !candidate.forced {
                self.rounds += 1;
            }
        } else if self.counted_wave != Some(self.wave) {
            self.counted_wave = Some(self.wave);
            self.rounds += 1;
        }
    }

    fn status(&self) -> (&'static str, &'static str) {
        if self.stopped {
            ("cancelled", "cancelled")
        } else if self.started > 0
            && self.success == 0
            && self.failures == 0
            && self.user_skipped > 0
        {
            // Every running step of this request was skipped by the user.
            ("completed", "user_skipped")
        } else if matches!(self.routing, Routing::Failed) {
            ("completed", "no_members")
        } else if self.serial_failed || (self.failures > 0 && self.success == 0) {
            ("failed", "failed")
        } else if self.capped {
            ("completed", "round_cap")
        } else if self.started == 0
            || (!self.admission.reactions_enabled && !self.admission.external_owner)
        {
            ("completed", "no_members")
        } else {
            ("completed", "all_passed")
        }
    }
}

#[derive(Clone)]
struct Lease {
    value: Value,
    request: String,
    step: String,
    attempt: String,
    candidate: Candidate,
    invalidated: bool,
    publication: Publication,
}

#[derive(Clone, Copy)]
enum Publication {
    None,
    Granted,
    Resolved(Option<u64>),
}

struct Group {
    id: String,
    epoch: String,
    revision: Option<Value>,
    members: Arc<[Member]>,
    requests: VecDeque<Request>,
    admission_ids: HashSet<String>,
    send_ids: HashSet<String>,
    active: HashMap<String, Lease>,
    paused: HashMap<String, Lease>,
    retired: HashMap<String, Request>,
    settled: Vec<Value>,
    waiters: HashMap<String, Lease>,
    ordinal: u64,
    serial: u64,
    work_through: Option<u64>,
    cancelled: bool,
    last: (&'static str, &'static str),
    rounds: u64,
    trigger: Option<u64>,
}

impl Group {
    fn new(id: String, epoch: String) -> Self {
        Self {
            id,
            epoch,
            revision: None,
            members: Arc::from([]),
            requests: VecDeque::new(),
            admission_ids: HashSet::new(),
            send_ids: HashSet::new(),
            active: HashMap::new(),
            paused: HashMap::new(),
            retired: HashMap::new(),
            settled: Vec::new(),
            waiters: HashMap::new(),
            ordinal: 0,
            serial: 0,
            work_through: None,
            cancelled: false,
            last: ("completed", "no_members"),
            rounds: 0,
            trigger: None,
        }
    }

    fn admit(&mut self, params: Value) -> Result<Value, &'static str> {
        let mut admission: Admission =
            serde_json::from_value(params).map_err(|_| "invalid_group_admission")?;
        if admission.group_id != self.id
            || !valid_id(&admission.request_id)
            || admission
                .client_send_id
                .as_deref()
                .is_some_and(|id| !valid_id(id))
            || !valid_revision(&admission.roster_revision)
            || admission.max_rounds == 0
            || admission.max_rounds > 100
        {
            return Err("invalid_group_admission");
        }
        let member_ids: HashSet<&str> = admission
            .members
            .iter()
            .map(|member| member.id.as_str())
            .collect();
        if member_ids.len() != admission.members.len()
            || admission
                .members
                .iter()
                .any(|member| !valid_id(&member.id) || !valid_revision(&member.config_revision))
            || admission
                .speaker_id
                .iter()
                .chain(admission.mentioned_ids.iter())
                .any(|id| !member_ids.contains(id.as_str()))
        {
            return Err("invalid_group_roster");
        }
        if self
            .revision
            .as_ref()
            .is_some_and(|revision| revision != &admission.roster_revision)
        {
            return Err("group_roster_changed");
        }
        if self.admission_ids.contains(&admission.request_id)
            || admission
                .client_send_id
                .as_ref()
                .is_some_and(|id| self.send_ids.contains(id))
        {
            return Err("duplicate_group_admission");
        }
        if self.members.as_ref() != admission.members.as_slice() {
            self.members = Arc::from(std::mem::take(&mut admission.members));
        } else {
            admission.members = Vec::new();
        }
        self.revision = Some(admission.roster_revision.clone());
        self.admission_ids.insert(admission.request_id.clone());
        if let Some(id) = &admission.client_send_id {
            self.send_ids.insert(id.clone());
        }
        self.paused.clear();
        self.retired.clear();
        self.waiters.clear();
        self.cancelled = false;
        self.ordinal += 1;
        self.trigger = admission.user_seq;
        self.rounds = 0;
        self.requests
            .push_back(Request::new(admission, self.members.clone(), self.ordinal));
        Ok(json!({"accepted": true, "ordinal": self.ordinal}))
    }

    fn lease(&mut self, request: &Request, candidate: Candidate) -> Lease {
        self.serial += 1;
        let attempt = format!("{}-{}", self.epoch, self.serial);
        let step = attempt.clone();
        let value = json!({
            "groupId": self.id, "chainEpoch": self.epoch, "requestId": request.admission.request_id,
            "clientSendId": request.admission.client_send_id, "ordinal": request.ordinal,
            "waveId": format!("{}-{}", request.ordinal, request.wave),
            "triggerSeq": request.trigger, "visibilitySeq": request.visibility, "workThroughSeq": self.work_through,
            "rosterRevision": request.admission.roster_revision, "memberId": candidate.member,
            "configRevision": request.members.iter().find(|member| member.id == candidate.member).map(|member| &member.config_revision),
            "stepId": step, "attemptId": attempt, "source": candidate.source, "mode": candidate.mode,
            "forced": candidate.forced,"privateNotice": request.admission.private_notice,"noticeSeq":request.admission.notice_seq,
        });
        Lease {
            value,
            request: request.admission.request_id.clone(),
            step,
            attempt,
            candidate,
            invalidated: false,
            publication: Publication::None,
        }
    }

    #[cfg(test)]
    fn next(&mut self) -> Value {
        self.next_with_work(
            &HashMap::new(),
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
        )
    }

    fn next_with_work(
        &mut self,
        pending: &HashMap<String, BTreeMap<String, String>>,
        commands: &HashMap<String, Vec<String>>,
        running: &HashSet<String>,
        delegations_running: &HashSet<String>,
        delegations_ready: &HashMap<String, Vec<DelegationWake>>,
    ) -> Value {
        let mut dispatch = Vec::new();
        let mut busy: HashSet<_> = self.active.keys().cloned().collect();
        let count = self.requests.len();
        let mut earlier_busy = false;
        let mut owner_barrier = false;
        for _ in 0..count {
            let mut request = self.requests.pop_front().unwrap();
            let request_id = request.admission.request_id.clone();
            let had_active = self
                .active
                .values()
                .any(|lease| lease.request == request_id);
            // An empty list still pins a send while a command runs. A settled
            // member is removed by the worker only after receiving its lease.
            let waiting_commands = commands.get(&request_id);
            let has_running = running.contains(&request_id);
            let has_delegations_running = delegations_running.contains(&request_id);
            let ready_delegations = delegations_ready.get(&request_id);
            let remaining = pending.get(&request_id).filter(|jobs| !jobs.is_empty());
            request.retain_open(remaining, &self.active);
            if earlier_busy && !request.admission.parallel {
                self.requests.push_back(request);
                continue;
            }
            if !request.stopped
                && !request.speaker_pending
                && !matches!(request.routing, Routing::Failed)
                && request.candidate(&busy, owner_barrier).is_none()
                && !request.wave_pending(&self.active)
                && (!had_active || request.admission.parallel)
            {
                // Once a directed wave settles, later public replies can trigger another
                // wave while unrelated members finish their existing leases.
                request.new_wave();
            }
            let dispatched_before = dispatch.len();
            while let Some(candidate) = request.candidate(&busy, owner_barrier) {
                if candidate.source == "speaker" {
                    request.speaker_pending = false;
                }
                if candidate.mode == "owner" {
                    request.routing = Routing::Waiting;
                }
                request.planned.insert(candidate.member.clone());
                request.mentions.retain(|id| id != &candidate.member);
                request.charge(&candidate);
                request.started += 1;
                let mut lease = self.lease(&request, candidate);
                request.attach_assignment(&mut lease);
                if let Some(from_step) = request.resume_from.remove(&lease.candidate.member) {
                    lease.value["resumeFrom"] = json!(from_step);
                }
                if lease.candidate.mode == "owner" {
                    let mut results = std::mem::take(&mut request.handoffs.results);
                    results.retain(|v| remaining.and_then(|m| m.get(v["workId"].as_str()?))
                        .is_some_and(|state| state == "open"));
                    if !results.is_empty() {
                        lease.value["handoffResults"] = Value::Array(results);
                    }
                }
                busy.insert(lease.candidate.member.clone());
                dispatch.push(lease.value.clone());
                eprintln!("[rust-core] host_group_orchestration=v1 group_dispatch");
                self.active.insert(lease.candidate.member.clone(), lease);
            }
            let mut waiting_notice = false;
            if !request.stopped && !request.serial_failed
                && let Some(members) = waiting_commands
            {
                for member in members {
                    if !request.has_member(member) {
                        continue;
                    }
                    if busy.contains(member)
                        || ((!request.admission.parallel
                            || (!request.admission.reactions_enabled && !request.admission.external_owner))
                            && !busy.is_empty())
                    {
                        waiting_notice = true;
                        continue;
                    }
                    if request.rounds >= request.admission.max_rounds {
                        request.capped = true;
                        break;
                    }
                    request.rounds += 1;
                    request.started += 1;
                    let lease = self.lease(
                        &request,
                        Candidate {
                            member: member.clone(),
                            mode: "reaction",
                            source: "job-settled",
                            forced: false,
                        },
                    );
                    busy.insert(member.clone());
                    dispatch.push(lease.value.clone());
                    self.active.insert(member.clone(), lease);
                }
            }
            let mut waiting_delegation = false;
            if !request.stopped
                && !request.capped
                && !request.speaker_pending
                && let Some(wakes) = ready_delegations
                && !wakes.is_empty()
            {
                for wake in wakes {
                    if !request.has_member(&wake.member) {
                        continue;
                    }
                    // A member already running or just dispatched for this request
                    // will consume the pending delegation reminder in that step.
                    if self
                        .active
                        .get(&wake.member)
                        .is_some_and(|lease| lease.request == request_id)
                    {
                        continue;
                    }
                    let is_owner = request.admission.owner_id.as_deref()
                        == Some(wake.member.as_str())
                        && request.admission.reactions_enabled
                        && !request.admission.external_owner;
                    // When recovering from a prior serial-wave failure (`serial_failed`),
                    // ignore un-dispatched candidates from the aborted serial wave without
                    // mutating `request.routing` before guards pass, while still preserving
                    // real active-member mutual exclusion (`self.active`).
                    let wave_blocks = if request.serial_failed {
                        self.active
                            .values()
                            .any(|lease| lease.request == request_id)
                    } else {
                        request.wave_pending(&self.active)
                    };
                    let blocked_by_wave = wave_blocks
                        || (is_owner
                            && (owner_barrier || (had_active && !request.admission.parallel)));
                    let blocked_by_busy = busy.contains(&wake.member)
                        || ((!request.admission.parallel
                            || (!request.admission.reactions_enabled
                                && !request.admission.external_owner))
                            && !busy.is_empty());
                    if blocked_by_wave || blocked_by_busy {
                        waiting_delegation = true;
                        continue;
                    }
                    if request.rounds >= request.admission.max_rounds {
                        request.capped = true;
                        break;
                    }
                    if let Some((seq, _)) = request.last_message.take() {
                        request.visibility = request.visibility.max(seq);
                    }
                    if let Some(through) = self.work_through {
                        request.visibility = request.visibility.max(through);
                    }
                    request.serial_failed = false;
                    request.wave += 1;
                    request.author = None;
                    request.resume_from.clear();
                    request.handoffs.assigned.clear();
                    request.planned.clear();
                    request.routing = if is_owner {
                        Routing::Waiting
                    } else {
                        Routing::Ready(Some(Vec::new()))
                    };
                    let candidate = Candidate {
                        member: wake.member.clone(),
                        source: "delegation-settled",
                        mode: if is_owner { "owner" } else { "reaction" },
                        forced: false,
                    };
                    request.planned.insert(candidate.member.clone());
                    let before_rounds = request.rounds;
                    request.charge(&candidate);
                    if request.rounds == before_rounds {
                        request.rounds += 1;
                    }
                    request.started += 1;
                    let mut lease = self.lease(&request, candidate);
                    lease.value["delegationWake"] = json!({
                        "execution": wake.execution,
                        "work": wake.work,
                        "claimSeq": wake.claim_seq,
                        "eventSeq": wake.event_seq,
                    });
                    if is_owner {
                        let mut results = std::mem::take(&mut request.handoffs.results);
                        results.retain(|v| {
                            remaining
                                .and_then(|m| m.get(v["workId"].as_str()?))
                                .is_some_and(|state| state == "open")
                        });
                        if !results.is_empty() {
                            lease.value["handoffResults"] = Value::Array(results);
                        }
                    }
                    busy.insert(wake.member.clone());
                    dispatch.push(lease.value.clone());
                    eprintln!("[rust-core] host_group_orchestration=v1 group_dispatch");
                    self.active.insert(wake.member.clone(), lease);
                }
            }
            if request.ordinal == self.ordinal {
                self.rounds = request.rounds;
                self.trigger = request.trigger;
            }
            let active_or_waiting = had_active
                || dispatch.len() > dispatched_before
                || request.waiting(&busy, owner_barrier);
            let has_eligible_ready_delegation = ready_delegations
                .is_some_and(|w| w.iter().any(|item| request.has_member(&item.member)));
            if !active_or_waiting
                && !request.stopped
                && !request.capped
                && (waiting_delegation || has_delegations_running || has_eligible_ready_delegation)
                && request.rounds >= request.admission.max_rounds
            {
                request.capped = true;
            }
            let delegation_sleep = !request.stopped
                && !request.capped
                && request.rounds < request.admission.max_rounds
                && (has_delegations_running || waiting_delegation);
            if active_or_waiting {
                earlier_busy = true;
                owner_barrier |= request.blocks_later_owner(&self.active);
                self.requests.push_back(request);
            } else if waiting_notice
                || has_running
                || waiting_commands.is_some_and(|v| v.is_empty())
                || delegation_sleep
            {
                // Sleeping jobs and in-flight delegations do not take the serial floor from a later user send.
                self.requests.push_back(request);
            } else {
                let status = request.status();
                if request.ordinal == self.ordinal {
                    self.last = status;
                }
                self.settled.push(json!({"requestId": request.admission.request_id,"status":status.0,"reason":status.1,"latest":request.ordinal == self.ordinal}));
                let related: Vec<String> = self
                    .waiters
                    .iter()
                    .filter(|(_, lease)| lease.request == request.admission.request_id)
                    .map(|(step, _)| step.clone())
                    .collect();
                // Retain a full planning snapshot only once for paused steps of this request.
                if !related.is_empty() && !request.stopped {
                    self.restore_paused(request, related);
                }
            }
        }
        let idle = self.requests.is_empty() && self.active.is_empty();
        let (status, reason) = if idle { self.last } else { ("running", "") };
        json!({"dispatch":dispatch,"settled":std::mem::take(&mut self.settled),
            "idle":idle,"status":status,"reason":reason,"rounds":self.rounds,
            "triggerSeq":self.trigger,"retryable":self.paused.len()})
    }
}
impl Request {
    fn blocks_later_owner(&self, active: &HashMap<String, Lease>) -> bool {
        if self.stopped || self.serial_failed {
            return false;
        }
        if !self.admission.parallel {
            return self.wave_pending(active);
        }
        // Preserve FIFO for owner planning. Routed members keep only their own wave open.
        match self.routing {
            Routing::Waiting => true,
            Routing::Unplanned => {
                !self.admission.private_notice
                    && self.admission.reactions_enabled
                    && self.trigger.is_some()
                    && self.admission.owner_id.as_deref().is_some_and(|owner| {
                        self.has_member(owner)
                            && (self.can_count() || self.mentions.iter().any(|id| id == owner))
                    })
            }
            Routing::Ready(_) | Routing::Failed => false,
        }
    }

    fn wave_pending(&self, active: &HashMap<String, Lease>) -> bool {
        if self.stopped {
            return false;
        }
        match &self.routing {
            Routing::Waiting => true,
            Routing::Ready(Some(targets)) => targets.iter().any(|id| {
                active
                    .get(id)
                    .is_some_and(|lease| lease.request == self.admission.request_id)
                    || (self.eligible(id) && self.can_count())
            }),
            _ => false,
        }
    }

    fn waiting(&self, busy: &HashSet<String>, earlier_busy: bool) -> bool {
        if self.stopped || self.serial_failed {
            return false;
        }
        if self.speaker_pending {
            return true;
        }
        if matches!(self.routing, Routing::Failed) {
            return false;
        }
        if matches!(self.routing, Routing::Waiting) {
            return true;
        }
        if self.mentions.iter().any(|id| self.eligible(id))
            && (self.admission.parallel || !self.admission.reactions_enabled || self.can_count())
        {
            return true;
        }
        if !self.admission.reactions_enabled || self.trigger.is_none() || !self.can_count() {
            return false;
        }
        match &self.routing {
            Routing::Unplanned => self
                .admission
                .owner_id
                .as_ref()
                .is_some_and(|id| earlier_busy || busy.contains(id)),
            Routing::Ready(allowed) => self.members.iter().any(|member| {
                self.eligible(&member.id)
                    && busy.contains(&member.id)
                    && allowed.as_ref().is_none_or(|ids| ids.contains(&member.id))
            }),
            Routing::Waiting | Routing::Failed => false,
        }
    }
}

impl Group {
    fn restore_paused(&mut self, request: Request, related: Vec<String>) {
        for step in related {
            if let Some(lease) = self.waiters.remove(&step) {
                self.paused.insert(step, lease);
            }
        }
        self.retired
            .insert(request.admission.request_id.clone(), request);
    }

    fn lookup(&mut self, params: &Value) -> Result<&mut Lease, &'static str> {
        let given = &params["lease"];
        let member = given["memberId"].as_str().ok_or("invalid_group_lease")?;
        let actual = self.active.get_mut(member).ok_or("stale_group_lease")?;
        if &actual.value != given {
            return Err("stale_group_lease");
        }
        Ok(actual)
    }

    // A mention gets a reservation immediately, but may still be waiting
    // for the floor while this request's owner commits the assignment.
    fn start_mention(&mut self, params: Value) -> Result<Value, &'static str> {
        let mut lease = self.lookup(&params)?.clone();
        if lease.candidate.source != "mention" || lease.invalidated {
            return Err("stale_group_lease");
        }
        let request = self.requests.iter_mut()
            .find(|r| r.admission.request_id == lease.request)
            .ok_or("stale_group_lease")?;
        request.attach_assignment(&mut lease);
        if lease.value["offeredWork"].is_object() {
            request.planned.insert(lease.candidate.member.clone());
            lease.value["workThroughSeq"] = json!(self.work_through);
        }
        let value = lease.value.clone();
        self.active.insert(lease.candidate.member.clone(), lease);
        Ok(json!({"lease":value}))
    }

    fn prepare(&mut self, params: Value) -> Result<Value, &'static str> {
        let lease = self.lookup(&params)?;
        if lease.invalidated {
            return Err("stale_group_lease");
        }
        if !matches!(lease.publication, Publication::None) {
            return Err("duplicate_group_publication");
        }
        lease.publication = Publication::Granted;
        Ok(json!({"allowed":true}))
    }

    fn ack(&mut self, params: Value) -> Result<Value, &'static str> {
        let seq = match &params["publicSeq"] {
            Value::Null => None,
            value => Some(
                value
                    .as_u64()
                    .filter(|seq| *seq > 0)
                    .ok_or("invalid_public_seq")?,
            ),
        };
        let lease = self.lookup(&params)?;
        if !matches!(lease.publication, Publication::Granted) {
            return Err("unexpected_group_publication");
        }
        if let Some(seq) = seq {
            if lease.value["visibilitySeq"]
                .as_u64()
                .is_some_and(|floor| seq <= floor)
            {
                return Err("invalid_public_seq");
            }
        }
        // A public intent does not finish the lease or schedule another wave.
        lease.publication = if params["declaration"] == true && lease.candidate.mode == "reaction" {
            Publication::None
        } else {
            Publication::Resolved(seq)
        };
        Ok(json!({}))
    }

    fn complete(&mut self, params: Value) -> Result<Value, &'static str> {
        let status = params["status"].as_str().ok_or("invalid_group_result")?;
        let failed = matches!(status, "failed" | "correction");
        if !failed
            && !matches!(
                status,
                "replied" | "passed" | "empty" | "forced_pass" | "forced_empty" | "cancelled"
            )
        {
            return Err("invalid_group_result");
        }
        let user_skipped = params["userSkipped"].as_bool().unwrap_or(false);
        if user_skipped && status != "cancelled" {
            return Err("invalid_group_result");
        }
        let retryable = params["retryable"].as_bool().unwrap_or(false);
        if retryable && !failed {
            return Err("invalid_group_result");
        }
        let offers: Vec<handoff::Offer> = match params.get("offers") {
            Some(value) => serde_json::from_value(value.clone()).map_err(|_| "invalid_pending_work")?,
            None => Vec::new(),
        };
        let route = if params["routeIds"].is_null() {
            None
        } else {
            let route: Vec<String> = serde_json::from_value(params["routeIds"].clone())
                .map_err(|_| "invalid_group_route")?;
            if route.iter().any(|id| !valid_id(id)) {
                return Err("invalid_group_route");
            }
            Some(route)
        };
        let lease = self.lookup(&params)?.clone();
        if matches!(lease.publication, Publication::Granted) {
            return Err("group_publication_pending");
        }
        if route.is_some() && lease.candidate.mode != "owner" {
            return Err("invalid_group_route");
        }
        let committed = match lease.publication {
            Publication::Resolved(seq) => seq,
            _ => None,
        };
        if status == "replied" && committed.is_none() {
            return Err("group_publication_missing");
        }
        self.active.remove(&lease.candidate.member);
        let request = self
            .requests
            .iter_mut()
            .find(|request| request.admission.request_id == lease.request)
            .ok_or("stale_group_lease")?;
        // A solo owner's background delivery is already its reply.
        let solo_delivery = lease.candidate.source == "job-settled"
            && status == "replied"
            && request.members.len() == 1
            && request.admission.owner_id.as_ref() == Some(&lease.candidate.member)
            ;
        if let Some(seq) = committed.filter(|_| lease.candidate.mode != "owner" && !solo_delivery) {
            if request
                .last_message
                .as_ref()
                .is_none_or(|(last, _)| seq > *last)
            {
                request.last_message = Some((seq, lease.candidate.member.clone()));
            }
        }
        if request.stopped || lease.invalidated {
            return Ok(json!({}));
        }
        if !request.admission.parallel && lease.candidate.source == "speaker" && committed.is_some()
        {
            request.new_wave();
        }
        if failed {
            request.failures += 1;
            if !request.admission.parallel && lease.candidate.mode != "owner" {
                request.serial_failed = true;
            }
            if retryable && request.ordinal == self.ordinal {
                self.waiters.insert(lease.step.clone(), lease.clone());
            }
        } else if status == "cancelled" {
            // A skipped step neither fails nor succeeds; other parallel
            // members keep running and the request only settles as skipped
            // when nothing else was produced.
            if user_skipped {
                request.user_skipped += 1;
            }
        } else {
            request.success += 1;
        }
        request.record_response(&lease, status, &params["rejectedClaims"]);
        if lease.candidate.mode == "owner" {
            request.routing = if failed {
                Routing::Failed
            } else if status == "cancelled" {
                if user_skipped {
                    // Keep the request alive for explicitly mentioned members;
                    // the owner step is finished and never re-runs.
                    Routing::Ready(Some(Vec::new()))
                } else {
                    Routing::Failed
                }
            } else {
                let mut seen = HashSet::new();
                let member = &lease.candidate.member;
                let mut selected: Vec<String> = route
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|id| id != member && request.has_member(id) && seen.insert(id.clone()))
                    .collect();
                request.handoffs.published = params["assignmentSeqs"].clone();
                let has_uninvited_self_publish = offers.iter().any(|o| {
                    o.published_here && o.invited.is_none() && o.previous.is_none()
                        && !o.unavailable.contains_key(member.as_str())
                });
                request.route_work(&lease, &mut selected, offers, committed);
                let self_claim = request.admission.owner_id.as_deref() == Some(member.as_str())
                    && selected.is_empty() && has_uninvited_self_publish;
                let mut resume_targets: Vec<String> = Vec::new();
                if let Some(arr) = params["resumeMembers"].as_array() {
                    for item in arr {
                        if let Some(m) = item.as_str()
                            && !resume_targets.iter().any(|x| x == m)
                        {
                            resume_targets.push(m.to_owned());
                        }
                    }
                } else if let Some(m) = params["resumeMember"].as_str() {
                    resume_targets.push(m.to_owned());
                }
                let mut self_resume = false;
                for target in &resume_targets {
                    if target == member || selected.iter().any(|id| id == target) {
                        request.planned.remove(target);
                        request.resume_from.insert(target.clone(), lease.step.clone());
                        if target == member {
                            self_resume = true;
                        }
                    }
                }
                if (self_resume || self_claim) && !request.stopped {
                    request.wave+=1;
                    request.planned.clear();
                    request.author=None;
                    Routing::Unplanned
                } else {
                    Routing::Ready(Some(selected))
                }
            };
        }
        Ok(json!({}))
    }

    fn claim(&mut self, params: Value) -> Result<Value, &'static str> {
        let step = params["stepId"]
            .as_str()
            .filter(|id| valid_id(id))
            .ok_or("invalid_group_claim")?;
        let attempt = params["attemptId"]
            .as_str()
            .filter(|id| valid_id(id))
            .ok_or("invalid_group_claim")?;
        let retry = params["retry"].as_bool().ok_or("invalid_group_claim")?;
        if self.revision.as_ref() != params.get("rosterRevision")
            || !self.active.is_empty()
            || !self.requests.is_empty()
        {
            return Err("stale_group_attempt");
        }
        let paused = self.paused.get(step).ok_or("stale_group_attempt")?;
        if paused.attempt != attempt {
            return Err("stale_group_attempt");
        }
        let paused = self.paused.remove(step).unwrap();
        if !retry {
            if !self
                .paused
                .values()
                .any(|lease| lease.request == paused.request)
            {
                self.retired.remove(&paused.request);
            }
            return Ok(json!({}));
        }
        let mut request = self
            .retired
            .remove(&paused.request)
            .ok_or("stale_group_attempt")?;
        request.failures = request.failures.saturating_sub(1);
        request.serial_failed = false;
        self.serial += 1;
        let mut lease = paused;
        lease.attempt = format!("{}-{}", self.epoch, self.serial);
        lease.value["attemptId"] = json!(lease.attempt);
        lease.invalidated = false;
        lease.publication = Publication::None;
        let value = lease.value.clone();
        self.active.insert(lease.candidate.member.clone(), lease);
        self.requests.push_back(request);
        eprintln!("[rust-core] host_group_orchestration=v1 group_dispatch");
        Ok(json!({"lease": value}))
    }

    fn cancel(&mut self, params: Value) -> Result<Value, &'static str> {
        if let Some(id) = params["requestId"].as_str() {
            let mut members = Vec::new();
            for request in &mut self.requests {
                if request.admission.request_id == id {
                    request.stopped = true;
                }
            }
            for lease in self.active.values_mut().filter(|l| l.request == id) {
                lease.invalidated = true;
                members.push(lease.candidate.member.clone());
            }
            self.waiters.retain(|_, lease| lease.request != id);
            return Ok(json!({"members":members}));
        }
        let member = match &params["memberId"] {
            Value::Null => None,
            value => Some(
                value
                    .as_str()
                    .filter(|id| valid_id(id))
                    .ok_or("invalid_group_member")?,
            ),
        };
        let running = member.map_or_else(
            || {
                self.active
                    .values()
                    .next()
                    .map(|lease| lease.candidate.member.clone())
            },
            |member| self.active.get(member).map(|_| member.to_owned()),
        );
        let participant =
            member.is_none_or(|id| self.requests.iter().any(|request| request.has_member(id)));
        if participant && (!self.requests.is_empty() || !self.active.is_empty()) {
            self.stop();
        }
        Ok(
            json!({"cancelled":running.is_some(),"reactionChainStopped":self.cancelled && participant,"memberId":running}),
        )
    }

    fn stop(&mut self) {
        self.cancelled = true;
        self.last = ("cancelled", "cancelled");
        for request in &mut self.requests {
            request.stopped = true;
        }
        for lease in self.active.values_mut() {
            lease.invalidated = true;
        }
        self.paused.clear();
        self.retired.clear();
        self.waiters.clear();
    }

    fn invalidate(&mut self, params: Value) -> Result<Value, &'static str> {
        let revision = &params["rosterRevision"];
        if !valid_revision(revision) {
            return Err("invalid_group_roster");
        }
        self.stop();
        self.revision = Some(revision.clone());
        Ok(json!({}))
    }

    fn handle(&mut self, method: &str, params: Value) -> Result<Value, &'static str> {
        match method {
            "admit" => self.admit(params),
            "next" => {
                self.work_through = params["workThroughSeq"].as_u64();
                let pending = match params.get("pendingWork") {
                    Some(value) => {
                        serde_json::from_value(value.clone()).map_err(|_| "invalid_pending_work")?
                    }
                    None => HashMap::new(),
                };
                let jobs = match params.get("commandJobs") {
                    Some(value) => {
                        serde_json::from_value(value.clone()).map_err(|_| "invalid_command_jobs")?
                    }
                    None => HashMap::new(),
                };
                let running = match params.get("commandRunning") {
                    Some(value) => serde_json::from_value(value.clone())
                        .map_err(|_| "invalid_running_commands")?,
                    None => HashSet::new(),
                };
                let delegations_running = match params.get("delegationsRunning") {
                    Some(value) => serde_json::from_value(value.clone())
                        .map_err(|_| "invalid_running_delegations")?,
                    None => HashSet::new(),
                };
                let delegations_ready = match params.get("delegationsReady") {
                    Some(value) => serde_json::from_value(value.clone())
                        .map_err(|_| "invalid_ready_delegations")?,
                    None => HashMap::new(),
                };
                Ok(self.next_with_work(
                    &pending,
                    &jobs,
                    &running,
                    &delegations_running,
                    &delegations_ready,
                ))
            }
            "startMention" => self.start_mention(params),
            "preparePublication" => self.prepare(params),
            "ackPublication" => self.ack(params),
            "complete" => self.complete(params),
            "claim" => self.claim(params),
            "resumeApproved" => {
                let r = self
                    .requests
                    .iter_mut()
                    .find(|r| r.admission.request_id == params["requestId"])
                    .ok_or("unknown_request")?;
                if !r.stopped && r.admission.awaiting_decision && r.rounds < r.admission.max_rounds
                {
                    r.rounds += 1;
                    r.planned.clear();
                    r.author = None;
                    r.mentions = r.admission.mentioned_ids.iter().cloned().collect();
                }
                Ok(json!({}))
            }
            "cancel" => self.cancel(params),
            "invalidate" => self.invalidate(params),
            "finish" if self.active.is_empty() && self.requests.is_empty() => Ok(json!({})),
            "finish" => Err("group_not_settled"),
            _ => Err("unknown_group_method"),
        }
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_ID && !value.chars().any(char::is_control)
}

fn valid_revision(value: &Value) -> bool {
    value.as_u64().is_some() || value.as_str().is_some_and(valid_id)
}

#[derive(Default)]
struct Registry {
    live: HashMap<String, String>,
    // Only a new chain in this group, a matching resume or explicit discard retires a pause.
    parked: HashMap<String, Group>,
}

impl Registry {
    fn start(&mut self, id: &str, epoch: &str, resume: bool) -> Result<Group, &'static str> {
        if self.live.contains_key(id) {
            return Err("group_already_running");
        }
        let group = if resume {
            self.take_parked(id, epoch).ok_or("stale_group_attempt")?
        } else {
            self.parked.remove(id);
            Group::new(id.to_owned(), epoch.to_owned())
        };
        self.live.insert(id.to_owned(), epoch.to_owned());
        Ok(group)
    }

    fn can_park(group: &Group) -> bool {
        group.requests.is_empty() && group.active.is_empty() && !group.paused.is_empty()
    }

    fn park(&mut self, group: Group) {
        debug_assert!(Self::can_park(&group));
        self.finish(&group.id, &group.epoch);
        self.parked.insert(group.id.clone(), group);
    }

    fn take_parked(&mut self, id: &str, epoch: &str) -> Option<Group> {
        if self.parked.get(id)?.epoch == epoch {
            self.parked.remove(id)
        } else {
            None
        }
    }

    fn discard(&mut self, id: &str, epoch: &str) {
        self.take_parked(id, epoch);
    }

    fn finish(&mut self, id: &str, epoch: &str) {
        if self.live.get(id).is_some_and(|current| current == epoch) {
            self.live.remove(id);
        }
    }
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Mutex::default)
}

pub(crate) fn discard_parked(payload: &Value) -> Result<(), &'static str> {
    if let (Some(id), Some(epoch)) = (
        payload["groupId"].as_str().filter(|id| valid_id(id)),
        payload["chainEpoch"].as_str().filter(|epoch| valid_id(epoch)),
    ) {
        registry()
            .lock()
            .map_err(|_| "group_registry_unavailable")?
            .discard(id, epoch);
    }
    Ok(())
}

/// The guard also covers transport cancellation while Rust is waiting on a reply credit.
struct RunningGroup<'a> {
    id: &'a str,
    epoch: &'a str,
    parked: bool,
}

impl Drop for RunningGroup<'_> {
    fn drop(&mut self) {
        if !self.parked {
            if let Ok(mut registry) = registry().lock() {
                registry.finish(self.id, self.epoch);
            }
        }
    }
}

pub async fn run(data: Value, mut commands: ExecInput, sink: ExecSink) -> Result<(), &'static str> {
    let id = data["groupId"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or("invalid_group_id")?;
    let epoch = data["chainEpoch"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or("invalid_group_epoch")?;
    let resume = match data.get("resume") {
        None => false,
        Some(value) => value.as_bool().ok_or("invalid_group_resume")?,
    };
    let mut group = registry()
        .lock()
        .map_err(|_| "group_registry_unavailable")?
        .start(id, epoch, resume)?;
    let mut running = RunningGroup {
        id,
        epoch,
        parked: false,
    };
    let mut last_id = 0;
    while let Some(command) = commands.recv().await {
        match command {
            ExecCommand::Action { action, payload } if action == "group" => {
                let id = payload["id"]
                    .as_u64()
                    .filter(|id| *id > last_id)
                    .ok_or("invalid_group_control_id")?;
                last_id = id;
                let method = payload["method"].as_str().unwrap_or_default();
                if method == "park" && Registry::can_park(&group) {
                    registry()
                        .lock()
                        .map_err(|_| "group_registry_unavailable")?
                        .park(group);
                    running.parked = true;
                    if let Err(error) = sink
                        .emit(json!({
                            "kind": "groupReply", "id": id, "result": {"parked": true}
                        }))
                        .await
                    {
                        if let Ok(mut registry) = registry().lock() {
                            registry.discard(running.id, running.epoch);
                        }
                        return Err(error);
                    }
                    return Ok(());
                }
                let result = if method == "park" {
                    Err("group_not_paused")
                } else {
                    group.handle(method, payload["params"].clone())
                };
                let finished = method == "finish" && result.is_ok();
                let event = match result {
                    Ok(result) => json!({"kind":"groupReply","id":id,"result":result}),
                    Err(error) => json!({"kind":"groupReply","id":id,"error":error}),
                };
                sink.emit(event).await?;
                if finished {
                    return Ok(());
                }
            }
            ExecCommand::Action { action, .. } if action == "finish" => {
                return group.handle("finish", Value::Null).map(|_| ());
            }
            ExecCommand::Cancel => return Err("cancelled"),
            _ => return Err("unexpected_group_command"),
        }
    }
    Err("worker_disconnected")
}

#[cfg(test)]
#[path = "group_execution_tests.rs"]
mod tests;

#[cfg(test)]
pub(crate) fn test_group_host(sid: String, epoch: String) -> impl FnMut(&Value) -> Value {
    let mut group = Group::new(sid, epoch);
    move |p: &Value| {
        let id = &p["id"];
        match group.handle(p["method"].as_str().unwrap(), p["params"].clone()) {
            Ok(v) => json!({"kind":"groupReply","id":id,"result":v}),
            Err(e) => json!({"kind":"groupReply","id":id,"error":e}),
        }
    }
}

#[cfg(test)]
mod delegation_tests {
    use super::*;

    fn setup_group(parallel: bool, max_rounds: u64) -> Group {
        let mut g = Group::new("coord".to_owned(), "ep-1".to_owned());
        let members = ["owner", "reader", "reviewer"]
            .map(|id| json!({"id": id, "configRevision": 1}));
        g.admit(json!({
            "groupId": "coord",
            "requestId": "req-1",
            "clientSendId": "send-1",
            "userSeq": 1,
            "visibilitySeq": 1,
            "rosterRevision": 1,
            "members": members,
            "mentionedIds": [],
            "ownerId": "owner",
            "parallel": parallel,
            "reactionsEnabled": true,
            "maxRounds": max_rounds,
        }))
        .unwrap();
        g
    }

    #[test]
    fn delegation_sleep_dual_children_wake_reviewer_twice_and_settle() {
        let mut g = setup_group(true, 10);
        // Wave 1: owner runs, dispatches two child groups, routes [].
        let w1 = g.next();
        let owner1 = w1["dispatch"][0].clone();
        assert_eq!(owner1["memberId"], "owner");
        assert_eq!(owner1["mode"], "owner");
        g.complete(json!({"lease": owner1, "status": "passed", "routeIds": []}))
            .unwrap();

        // Both child groups running -> parent sleeps without settling or spending rounds.
        let sleep = g
            .handle(
                "next",
                json!({
                    "workThroughSeq": 2,
                    "delegationsRunning": ["req-1"],
                    "delegationsReady": {},
                }),
            )
            .unwrap();
        assert_eq!(sleep["idle"], false);
        assert_eq!(sleep["status"], "running");
        assert!(sleep["dispatch"].as_array().unwrap().is_empty());
        assert_eq!(sleep["rounds"], 1);

        // Child A settles -> wakes owner in wave 2 with mode="owner", source="delegation-settled".
        let wake_a = g
            .handle(
                "next",
                json!({
                    "workThroughSeq": 3,
                    "delegationsRunning": ["req-1"],
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-1",
                            "work": "W1",
                            "claimSeq": 5,
                            "eventSeq": 10,
                        }]
                    }
                }),
            )
            .unwrap();
        assert_eq!(wake_a["dispatch"].as_array().unwrap().len(), 1);
        let owner2 = wake_a["dispatch"][0].clone();
        assert_eq!(owner2["memberId"], "owner");
        assert_eq!(owner2["mode"], "owner");
        assert_eq!(owner2["source"], "delegation-settled");
        assert_eq!(owner2["waveId"], "1-2");
        assert_eq!(owner2["visibilitySeq"], 3);
        assert_eq!(owner2["delegationWake"]["work"], "W1");
        assert_eq!(owner2["delegationWake"]["claimSeq"], 5);
        g.complete(json!({"lease": owner2, "status": "passed", "routeIds": ["reviewer"]}))
            .unwrap();

        // Reviewer is dispatched for Child A.
        let rev1_resp = g
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap();
        assert_eq!(rev1_resp["dispatch"].as_array().unwrap().len(), 1);
        let rev1 = rev1_resp["dispatch"][0].clone();
        assert_eq!(rev1["memberId"], "reviewer");

        // While reviewer is still busy, Child B settles -> MUST NOT clobber active wave.
        let while_busy = g
            .handle(
                "next",
                json!({
                    "workThroughSeq": 4,
                    "delegationsRunning": [],
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-1",
                            "work": "W1",
                            "claimSeq": 5,
                            "eventSeq": 11,
                        }]
                    }
                }),
            )
            .unwrap();
        assert!(while_busy["dispatch"].as_array().unwrap().is_empty());
        assert_eq!(while_busy["idle"], false);

        // Reviewer finishes (passed) -> wave settles -> owner wakes for Child B in wave 3.
        g.complete(json!({"lease": rev1, "status": "passed", "routeIds": null}))
            .unwrap();
        let wake_b = g
            .handle(
                "next",
                json!({
                    "workThroughSeq": 5,
                    "delegationsRunning": [],
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-1",
                            "work": "W1",
                            "claimSeq": 5,
                            "eventSeq": 11,
                        }]
                    }
                }),
            )
            .unwrap();
        assert_eq!(wake_b["dispatch"].as_array().unwrap().len(), 1);
        let owner3 = wake_b["dispatch"][0].clone();
        assert_eq!(owner3["memberId"], "owner");
        assert_eq!(owner3["mode"], "owner");
        assert_eq!(owner3["source"], "delegation-settled");
        assert_eq!(owner3["waveId"], "1-3");
        g.complete(json!({"lease": owner3, "status": "passed", "routeIds": ["reviewer"]}))
            .unwrap();

        // Reviewer can be routed a SECOND time because planned was cleared by wave 3.
        let rev2_resp = g.next();
        assert_eq!(rev2_resp["dispatch"].as_array().unwrap().len(), 1);
        let rev2 = rev2_resp["dispatch"][0].clone();
        assert_eq!(rev2["memberId"], "reviewer");
        g.complete(json!({"lease": rev2, "status": "passed", "routeIds": null}))
            .unwrap();

        // All delegations done -> parent settles naturally.
        let done = g.next();
        assert_eq!(done["idle"], true);
        assert_eq!(done["status"], "completed");
        assert_eq!(done["reason"], "all_passed");
    }

    #[test]
    fn delegation_ready_with_public_reply_avoids_duplicate_owner_dispatch() {
        let mut g = setup_group(true, 10);
        let owner1 = g.next()["dispatch"][0].clone();
        g.complete(json!({"lease": owner1, "status": "passed", "routeIds": ["reviewer"]}))
            .unwrap();
        let rev = g.next()["dispatch"][0].clone();
        g.prepare(json!({"lease": rev})).unwrap();
        g.ack(json!({"lease": rev, "publicSeq": 20})).unwrap();
        g.complete(json!({"lease": rev, "status": "replied", "routeIds": null}))
            .unwrap();

        // Both a public reply wave and a ready delegation target "owner" -> single ordinary owner lease.
        let next = g
            .handle(
                "next",
                json!({
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-1",
                            "work": "W1",
                            "claimSeq": 5,
                            "eventSeq": 12,
                        }]
                    }
                }),
            )
            .unwrap();
        let leases = next["dispatch"].as_array().unwrap();
        assert_eq!(leases.len(), 1);
        assert_eq!(leases[0]["memberId"], "owner");
        assert_eq!(leases[0]["mode"], "owner");
        assert_eq!(leases[0]["source"], "reaction");
    }

    #[test]
    fn delegation_sleep_cancel_round_cap_and_non_owner_wake() {
        // 1. Cancel while sleeping settles immediately as cancelled.
        let mut g = setup_group(true, 5);
        let owner1 = g.next()["dispatch"][0].clone();
        g.complete(json!({"lease": owner1, "status": "passed", "routeIds": []}))
            .unwrap();
        assert_eq!(
            g.handle("next", json!({"delegationsRunning": ["req-1"]}))
                .unwrap()["idle"],
            false
        );
        g.cancel(json!({"memberId": null})).unwrap();
        let cancelled = g
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap();
        assert_eq!(cancelled["idle"], true);
        assert_eq!(cancelled["status"], "cancelled");
        assert_eq!(cancelled["reason"], "cancelled");

        // 2. Round cap exhausted (max_rounds = 1, capped not yet set) settles as round_cap, never sleeps.
        let mut g = setup_group(true, 1);
        let owner1 = g.next()["dispatch"][0].clone();
        g.complete(json!({"lease": owner1, "status": "passed", "routeIds": []}))
            .unwrap();
        let capped = g
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap();
        assert_eq!(capped["idle"], true);
        assert_eq!(capped["status"], "completed");
        assert_eq!(capped["reason"], "round_cap");

        // 3. Non-owner wake runs mode="reaction", does not re-dispatch wave-1 peers, and public reply wakes owner.
        let mut g = setup_group(true, 10);
        let owner1 = g.next()["dispatch"][0].clone();
        g.complete(json!({"lease": owner1, "status": "passed", "routeIds": ["reader", "reviewer"]}))
            .unwrap();
        let peers = g.next();
        for lease in peers["dispatch"].as_array().unwrap() {
            g.complete(json!({"lease": lease, "status": "passed", "routeIds": null}))
                .unwrap();
        }
        let non_owner = g
            .handle(
                "next",
                json!({
                    "delegationsReady": {
                        "req-1": [{
                            "member": "reader",
                            "execution": "exec-r",
                            "work": "W2",
                            "claimSeq": 3,
                            "eventSeq": 20,
                        }]
                    }
                }),
            )
            .unwrap();
        let dispatched = non_owner["dispatch"].as_array().unwrap();
        assert_eq!(dispatched.len(), 1);
        assert_eq!(dispatched[0]["memberId"], "reader");
        assert_eq!(dispatched[0]["mode"], "reaction");
        assert_eq!(dispatched[0]["source"], "delegation-settled");
        g.prepare(json!({"lease": dispatched[0]})).unwrap();
        g.ack(json!({"lease": dispatched[0], "publicSeq": 30})).unwrap();
        g.complete(json!({"lease": dispatched[0], "status": "replied", "routeIds": null}))
            .unwrap();
        // Next tick triggers a fresh wave for owner (not reviewer).
        let follow = g.next();
        assert_eq!(follow["dispatch"].as_array().unwrap().len(), 1);
        assert_eq!(follow["dispatch"][0]["memberId"], "owner");
        assert_eq!(follow["dispatch"][0]["mode"], "owner");
    }

    #[test]
    fn delegation_sleep_survives_single_step_failure_and_recovers_on_last_child_wake() {
        // 1. Owner step fails while a sibling child delegation is running -> stays sleeping,
        //    and when the LAST child settles (delegationsRunning empty, delegationsReady non-empty),
        //    dispatches owner cleanly instead of dropping the wake.
        let mut g = setup_group(true, 10);
        let owner1 = g.next()["dispatch"][0].clone();
        g.complete(json!({"lease": owner1, "status": "failed", "retryable": false}))
            .unwrap();
        // Child delegation is still running: parent must stay sleeping (idle=false, not settled).
        let sleeping = g
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap();
        assert_eq!(sleeping["idle"], false);
        assert!(sleeping["settled"].as_array().unwrap().is_empty());

        // Last child finishes: delegationsRunning is now empty, delegationsReady wakes owner.
        let woken = g
            .handle(
                "next",
                json!({
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-last",
                            "work": "W-last",
                            "claimSeq": 2,
                            "eventSeq": 50,
                        }]
                    }
                }),
            )
            .unwrap();
        let dispatched = woken["dispatch"].as_array().unwrap();
        assert_eq!(dispatched.len(), 1);
        assert_eq!(dispatched[0]["memberId"], "owner");
        assert_eq!(dispatched[0]["mode"], "owner");
        assert_eq!(dispatched[0]["source"], "delegation-settled");
        g.complete(json!({"lease": dispatched[0], "status": "passed", "routeIds": []}))
            .unwrap();
        let done = g.next();
        assert_eq!(done["idle"], true);
        assert_eq!(done["settled"].as_array().unwrap().len(), 1);

        // 2. Serial 2-member wave: first member fails (serial_failed=true, second member un-dispatched
        //    in Routing::Ready(Some(["reader","reviewer"]))) while child is running.
        //    When last child settles, aborted serial wave MUST NOT block targeted wake of "reader".
        let mut g2 = setup_group(false, 10);
        let o1 = g2.next()["dispatch"][0].clone();
        g2.complete(json!({"lease": o1, "status": "passed", "routeIds": ["reader", "reviewer"]}))
            .unwrap();
        let first_peer = g2.next()["dispatch"][0].clone();
        assert_eq!(first_peer["memberId"], "reader");
        g2.complete(json!({"lease": first_peer, "status": "failed", "retryable": false}))
            .unwrap();
        // While child runs, parent stays sleeping (not settled, reviewer not dispatched).
        let s2 = g2
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap();
        assert_eq!(s2["idle"], false);
        assert!(s2["dispatch"].as_array().unwrap().is_empty());
        assert!(s2["settled"].as_array().unwrap().is_empty());
        // Last child finishes: delegationsReady wakes original delegating member ("reader") in reaction mode.
        let w2 = g2
            .handle(
                "next",
                json!({
                    "delegationsReady": {
                        "req-1": [{
                            "member": "reader",
                            "execution": "exec-s2",
                            "work": "W-s2",
                            "claimSeq": 4,
                            "eventSeq": 60,
                        }]
                    }
                }),
            )
            .unwrap();
        let d2 = w2["dispatch"].as_array().unwrap();
        assert_eq!(d2.len(), 1);
        assert_eq!(d2[0]["memberId"], "reader");
        assert_eq!(d2[0]["mode"], "reaction");
        assert_eq!(d2[0]["source"], "delegation-settled");
        g2.complete(json!({"lease": d2[0], "status": "passed", "routeIds": null}))
            .unwrap();
        let end2 = g2.next();
        assert_eq!(end2["idle"], true);
        assert_eq!(end2["settled"].as_array().unwrap().len(), 1);

        // 3. Explicit cancel while sleeping after single-step failure still settles immediately.
        let mut g3 = setup_group(true, 10);
        let o3 = g3.next()["dispatch"][0].clone();
        g3.complete(json!({"lease": o3, "status": "failed", "retryable": false}))
            .unwrap();
        assert_eq!(
            g3.handle("next", json!({"delegationsRunning": ["req-1"]}))
                .unwrap()["idle"],
            false
        );
        g3.cancel(json!({"memberId": null})).unwrap();
        let cancelled = g3
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap();
        assert_eq!(cancelled["idle"], true);
        assert_eq!(cancelled["status"], "cancelled");
    }

    #[test]
    fn delegation_wake_blocked_by_busy_or_round_cap_never_mutates_failed_routing() {
        // 1. Parallel group: admit req-1 with pending mention "reader" and fail owner on req-1,
        //    then admit req-0 so req-0 occupies owner (`blocked_by_busy == true`).
        //    Receiving delegationsReady for req-1 while owner is busy MUST NOT clear
        //    Routing::Failed or leak the suppressed mention before req-0 finishes.
        let members = ["owner", "reader", "reviewer"]
            .map(|id| json!({"id": id, "configRevision": 1}));
        let mut g = Group::new("coord".into(), "ep-par".into());
        g.admit(json!({
            "groupId": "coord",
            "requestId": "req-1",
            "clientSendId": "send-1",
            "userSeq": 1,
            "visibilitySeq": 1,
            "rosterRevision": 1,
            "members": members,
            "mentionedIds": ["reader"],
            "ownerId": "owner",
            "parallel": true,
            "reactionsEnabled": true,
            "maxRounds": 10,
        }))
        .unwrap();
        let r1_owner = g.next()["dispatch"][0].clone();
        assert_eq!(r1_owner["requestId"], "req-1");
        assert_eq!(r1_owner["memberId"], "owner");
        g.complete(json!({"lease": r1_owner, "status": "failed", "retryable": false}))
            .unwrap();
        // Keep req-1 sleeping with an active child delegation while admitting req-0 (takes owner busy).
        assert_eq!(
            g.handle("next", json!({"delegationsRunning": ["req-1"]}))
                .unwrap()["idle"],
            false
        );
        g.admit(json!({
            "groupId": "coord",
            "requestId": "req-0",
            "clientSendId": "send-0",
            "userSeq": 2,
            "visibilitySeq": 2,
            "rosterRevision": 1,
            "members": members,
            "mentionedIds": [],
            "ownerId": "owner",
            "parallel": true,
            "reactionsEnabled": true,
            "maxRounds": 10,
        }))
        .unwrap();
        let r0_owner = g
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap()["dispatch"][0]
            .clone();
        assert_eq!(r0_owner["requestId"], "req-0");
        assert_eq!(r0_owner["memberId"], "owner");

        // Now req-1's child finishes while req-0 still occupies owner -> blocked_by_busy!
        // req-1's suppressed mention ("reader") MUST NOT leak out while owner is busy.
        let blocked = g
            .handle(
                "next",
                json!({
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-r1",
                            "work": "W-r1",
                            "claimSeq": 1,
                            "eventSeq": 20,
                        }]
                    }
                }),
            )
            .unwrap();
        assert!(
            blocked["dispatch"].as_array().unwrap().is_empty(),
            "suppressed mention must not leak while owner is busy: {blocked}"
        );
        // Even on a subsequent next() without delegationsReady, req-1 stays failed (no mention leak).
        let still_blocked = g
            .handle("next", json!({"delegationsRunning": ["req-1"]}))
            .unwrap();
        assert!(
            still_blocked["dispatch"].as_array().unwrap().is_empty(),
            "Routing::Failed must remain intact after blocked wake: {still_blocked}"
        );

        // Once req-0 finishes and frees owner, req-1 wakes owner cleanly for its delegation!
        g.complete(json!({"lease": r0_owner, "status": "passed", "routeIds": []}))
            .unwrap();
        let woken = g
            .handle(
                "next",
                json!({
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-r1",
                            "work": "W-r1",
                            "claimSeq": 1,
                            "eventSeq": 20,
                        }]
                    }
                }),
            )
            .unwrap();
        let disp = woken["dispatch"].as_array().unwrap();
        assert_eq!(disp.len(), 1);
        assert_eq!(disp[0]["requestId"], "req-1");
        assert_eq!(disp[0]["memberId"], "owner");
        assert_eq!(disp[0]["source"], "delegation-settled");

        // 2. Round cap already reached while in Routing::Failed -> preserves failed status (not round_cap).
        let mut g_cap = setup_group(true, 1);
        let o_cap = g_cap.next()["dispatch"][0].clone();
        g_cap
            .complete(json!({"lease": o_cap, "status": "failed", "retryable": false}))
            .unwrap();
        let capped = g_cap
            .handle(
                "next",
                json!({
                    "delegationsReady": {
                        "req-1": [{
                            "member": "owner",
                            "execution": "exec-cap",
                            "work": "W-cap",
                            "claimSeq": 1,
                            "eventSeq": 30,
                        }]
                    }
                }),
            )
            .unwrap();
        assert_eq!(capped["idle"], true);
        assert_eq!(capped["settled"][0]["status"], "completed");
        assert_eq!(capped["settled"][0]["reason"], "no_members");
    }
}
