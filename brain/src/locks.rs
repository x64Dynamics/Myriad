use myriad_wire::BlockPos;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LockTarget {
    Block { dim: String, pos: BlockPos },
    Chunk { dim: String, cx: i32, cz: i32 },
    Entity { id: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockLease {
    pub owner_bot: String,
    pub target: LockTarget,
    pub acquired_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Default)]
pub struct ResourceLockManager {
    leases: Mutex<HashMap<LockTarget, LockLease>>,
}

impl ResourceLockManager {
    pub fn try_acquire(
        &self,
        owner_bot: &str,
        target: LockTarget,
        now_ms: u64,
        ttl_ms: u64,
    ) -> bool {
        let mut guard = self.leases.lock();
        guard.retain(|_, lease| lease.expires_at_ms > now_ms);

        if let Some(existing) = guard.get_mut(&target) {
            if existing.owner_bot == owner_bot {
                existing.expires_at_ms = now_ms + ttl_ms;
                return true;
            }
            return false;
        }
        guard.insert(
            target.clone(),
            LockLease {
                owner_bot: owner_bot.to_string(),
                target,
                acquired_at_ms: now_ms,
                expires_at_ms: now_ms + ttl_ms,
            },
        );
        true
    }

    pub fn release(&self, owner_bot: &str, target: &LockTarget) -> bool {
        let mut guard = self.leases.lock();
        if let Some(existing) = guard.get(target) {
            if existing.owner_bot == owner_bot {
                guard.remove(target);
                return true;
            }
        }
        false
    }

    pub fn release_all_for_bot(&self, owner_bot: &str) {
        let mut guard = self.leases.lock();
        guard.retain(|_, lease| lease.owner_bot != owner_bot);
    }

    pub fn active_leases(&self, now_ms: u64) -> Vec<LockLease> {
        let mut guard = self.leases.lock();
        guard.retain(|_, lease| lease.expires_at_ms > now_ms);
        guard.values().cloned().collect()
    }
}
