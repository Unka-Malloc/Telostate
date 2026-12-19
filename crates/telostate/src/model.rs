use crate::{Result, TelostateError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_MAX_WORKING_SLOTS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriadStatus {
    Active,
    Waiting,
    Closed,
    Abandoned,
}

impl TriadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Waiting => "waiting",
            Self::Closed => "closed",
            Self::Abandoned => "abandoned",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "active" => Ok(Self::Active),
            "waiting" => Ok(Self::Waiting),
            "closed" => Ok(Self::Closed),
            "abandoned" => Ok(Self::Abandoned),
            other => Err(TelostateError::InvalidArgument(format!(
                "unknown triad status: {other}"
            ))),
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Closed | Self::Abandoned)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginState {
    pub epoch: u32,
    pub summary: String,
    #[serde(default)]
    pub baseline_ref: Option<String>,
    #[serde(default)]
    pub invariants: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkingSlot {
    pub value: String,
    pub revision: u64,
    pub touched_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkingState {
    pub focus: String,
    #[serde(default)]
    pub blocker: Option<String>,
    pub max_slots: usize,
    pub touch_clock: u64,
    pub rewind_count: u32,
    #[serde(default)]
    pub slots: BTreeMap<String, WorkingSlot>,
}

impl WorkingState {
    pub fn new(focus: String, max_slots: usize) -> Self {
        Self {
            focus,
            blocker: None,
            max_slots: max_slots.max(1),
            touch_clock: 0,
            rewind_count: 0,
            slots: BTreeMap::new(),
        }
    }

    pub fn put_slot(&mut self, key: String, value: String) {
        self.touch_clock += 1;
        let clock = self.touch_clock;
        if let Some(existing) = self.slots.get_mut(&key) {
            existing.value = value;
            existing.revision += 1;
            existing.touched_seq = clock;
            return;
        }
        self.slots.insert(
            key,
            WorkingSlot {
                value,
                revision: 1,
                touched_seq: clock,
            },
        );
        while self.slots.len() > self.max_slots {
            let Some(oldest_key) = self
                .slots
                .iter()
                .min_by_key(|(_, slot)| slot.touched_seq)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.slots.remove(&oldest_key);
        }
    }

    pub fn compact_summary(&self) -> String {
        let mut parts = vec![format!("focus={}", self.focus)];
        if let Some(b) = &self.blocker {
            parts.push(format!("blocker={b}"));
        }
        for (k, v) in &self.slots {
            parts.push(format!("{k}={}", v.value));
        }
        parts.join("; ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosureCondition {
    pub condition_id: String,
    pub description: String,
    #[serde(default)]
    pub satisfied: bool,
    #[serde(default)]
    pub evidence_ref: Option<String>,
    #[serde(default)]
    pub evidence_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelosSpec {
    pub objective: String,
    pub revision: u32,
    pub conditions: Vec<ClosureCondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriadRecord {
    pub telos_id: String,
    pub status: TriadStatus,
    pub origin: OriginState,
    pub working: WorkingState,
    pub telos: TelosSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedEpoch {
    pub telos_id: String,
    pub epoch: u32,
    pub origin: OriginState,
    pub final_working: WorkingState,
    pub telos_snapshot: TelosSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchorProjection {
    pub anchor_id: String,
    pub epoch: u32,
    pub status: TriadStatus,
    pub origin_hint: String,
    pub baseline_ref: Option<String>,
    pub goal_hint: String,
    pub working_summary: String,
    pub unsatisfied_conditions: Vec<String>,
}
