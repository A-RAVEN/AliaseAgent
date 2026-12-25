//! A routing decision is not a new public trigger or a claim.
use super::*;

#[derive(Deserialize)]
pub(super) struct Offer {
    id: String,
    seq: u64,
    previous: Option<String>,
    invited: Option<String>,
    #[serde(default)]
    unavailable: BTreeMap<String, String>,
}

#[derive(Default)]
pub(super) struct Handoffs {
    // Consumed across waves, scoped to this one send. A new opening has a new seq.
    seen: HashSet<(String, u64, Vec<(String, Option<String>)>)>,
    pub(super) reminder_only: bool,
    // Dedicated invitations whose targets had already been scheduled or
    // were never normal speech candidates. Retire them when the work moves.
    dedicated: HashSet<String>,
    pub(super) assigned: HashMap<String, BTreeMap<String, u64>>,
    pub(super) results: Vec<Value>,
    pub(super) message: Option<u64>,
    pub(super) published: Value,
    pub(super) step: Option<String>,
}

impl Request {
    pub(super) fn route_work(
        &mut self,
        lease: &Lease,
        selected: &mut Vec<String>,
        offers: Vec<Offer>,
        message: Option<u64>,
    ) {
        self.handoffs.assigned.clear();
        self.handoffs.dedicated.clear();
        self.handoffs.message = message;
        self.handoffs.step = Some(lease.step.clone());
        let explicit = selected.clone();
        // A pending job cannot veto an ordinary answer to a new trigger.
        // Only a synthetic reminder must converge on a repeated assignment.
        let mut allowed = if self.handoffs.reminder_only {
            Vec::new()
        } else {
            explicit.clone()
        };
        for offer in &offers {
            let targets = if let Some(invited) = &offer.invited {
                vec![invited.clone()]
            } else if !explicit.is_empty() {
                explicit.clone()
            } else if let Some(old) = &offer.previous {
                vec![old.clone()]
            } else {
                continue;
            };
            let mut key = Vec::new();
            for id in targets {
                let obstacle = if !self.has_member(&id) {
                    Some("unavailable".to_owned())
                } else if id == lease.candidate.member {
                    Some("owner".to_owned())
                } else {
                    offer.unavailable.get(&id).cloned()
                };
                key.push((id, obstacle));
            }
            let mut sorted = key.clone();
            sorted.sort();
            if !self
                .handoffs
                .seen
                .insert((offer.id.clone(), offer.seq, sorted))
            {
                continue;
            }
            // Invalidate only this item's old reminder. The directed barrier
            // prevents the next one from racing ahead of its recipients.
            self.reminded.remove(&offer.id);
            for (id, obstacle) in key {
                if let Some(reason) = obstacle {
                    self.handoffs
                        .results
                        .push(json!({"workId":offer.id,"openingSeq":offer.seq,
                        "memberId":id,"ownerStepId":lease.step,"outcome":reason}));
                } else {
                    if !allowed.contains(&id) {
                        allowed.push(id.clone());
                    }
                    // A forced mention can already be in flight when the
                    // owner finishes. Its frozen input predates this job.
                    // The busy set still serializes the two steps.
                    if self.planned.remove(&id)
                        || !explicit.contains(&id)
                        || self.handoffs.reminder_only
                    {
                        self.handoffs.dedicated.insert(id.clone());
                    }
                    self.handoffs
                        .assigned
                        .entry(id)
                        .or_default()
                        .insert(offer.id.clone(), offer.seq);
                }
            }
        }
        if !offers.is_empty() {
            *selected = allowed;
        }
    }

    pub(super) fn retain_open(
        &mut self,
        pending: Option<&BTreeMap<String, String>>,
        active: &HashMap<String, Lease>,
    ) {
        let h = &mut self.handoffs;
        if h.assigned.is_empty() && h.dedicated.is_empty() {
            return;
        }
        h.assigned.retain(|_, jobs| {
            jobs.retain(|id, _| pending.and_then(|p| p.get(id)).is_some_and(|s| s == "open"));
            !jobs.is_empty()
        });
        if let Routing::Ready(Some(ids)) = &mut self.routing {
            // Claim removes the job from pending before the worker has
            // finished. Keep its directed barrier until that lease ends.
            ids.retain(|id| {
                !h.dedicated.contains(id)
                    || h.assigned.contains_key(id)
                    || active
                        .get(id)
                        .is_some_and(|l| l.request == self.admission.request_id)
            });
        }
    }

    pub(super) fn attach_assignment(&self, lease: &mut Lease) {
        let id = &lease.candidate.member;
        if lease.candidate.mode != "reaction" || lease.candidate.source == "job-settled" {
            return;
        }
        if let Routing::Ready(Some(ids)) = &self.routing
            && ids.contains(id)
        {
            if self
                .handoffs
                .published
                .as_array()
                .is_some_and(|a| !a.is_empty())
            {
                lease.value["assignmentSeqs"] = self.handoffs.published.clone();
                lease.value["assignmentAuthor"] = json!(self.admission.owner_id);
            }
            if let Some(seq) = self.handoffs.message {
                lease.value["assignmentSeq"] = json!(seq);
                lease.value["assignmentAuthor"] = json!(self.admission.owner_id);
            }
            if let Some(jobs) = self.handoffs.assigned.get(id) {
                lease.value["offeredWork"] = json!(jobs);
            }
            lease.value["ownerStepId"] = json!(self.handoffs.step);
        }
    }

    pub(super) fn record_response(&mut self, lease: &Lease, status: &str, rejected: &Value) {
        let Some(jobs) = lease.value["offeredWork"].as_object() else {
            return;
        };
        for (job, seq) in jobs {
            let refused = rejected
                .as_array()
                .is_some_and(|ids| ids.iter().any(|v| v == job));
            self.handoffs
                .results
                .push(json!({"workId":job,"openingSeq":seq,
                "memberId":lease.candidate.member,"ownerStepId":lease.value["ownerStepId"],
                "stepId":lease.step,"attemptId":lease.attempt,
                "outcome":if refused {"claim_rejected"} else {status}}));
        }
    }
}
