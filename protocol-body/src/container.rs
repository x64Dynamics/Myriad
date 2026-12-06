use myriad_wire::{ContainerClickOp, ItemStackWire, KinematicsPolicy};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct ScheduledClick {
    pub container_id: i32,
    pub op: ContainerClickOp,
    pub ready_at_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct PacketContainerDriver {
    pub open_container_id: i32,
    pub open_title: Option<String>,
    pub player_slots: Vec<ItemStackWire>,
    pub container_slots: Vec<ItemStackWire>,
    pub queue: VecDeque<ScheduledClick>,
    pub last_click_ms: u64,
}

impl PacketContainerDriver {
    pub fn enqueue_batch(
        &mut self,
        container_id: i32,
        ops: Vec<ContainerClickOp>,
        now_ms: u64,
        policy: &KinematicsPolicy,
    ) {
        let mut cursor = now_ms.max(self.last_click_ms) + policy.min_click_interval_ms as u64;
        for op in ops {
            let delay = op.delay_ms.max(policy.min_click_interval_ms) as u64;
            self.queue.push_back(ScheduledClick {
                container_id,
                op,
                ready_at_ms: cursor,
            });
            cursor += delay;
        }
    }

    pub fn pop_ready(&mut self, now_ms: u64) -> Option<ScheduledClick> {
        if let Some(front) = self.queue.front() {
            if now_ms >= front.ready_at_ms {
                let item = self.queue.pop_front();
                self.last_click_ms = now_ms;
                return item;
            }
        }
        None
    }

    /// Applies an inventory click locally so headless protocol bots keep immediate state consistency.
    pub fn apply_local_click(&mut self, slot_idx: i16, button: u8, click_mode: u8) {
        if click_mode == 1 {
            // Quick-move (shift click) between container_slots and player_slots
            if let Some(pos) = self.player_slots.iter().position(|s| s.slot == slot_idx) {
                let mut moved = self.player_slots.remove(pos);
                moved.slot = self.container_slots.len() as i16;
                self.container_slots.push(moved);
            } else if let Some(pos) = self.container_slots.iter().position(|s| s.slot == slot_idx) {
                let mut moved = self.container_slots.remove(pos);
                moved.slot = self.player_slots.len() as i16;
                self.player_slots.push(moved);
            }
        } else if click_mode == 0 && button == 0 {
            // Simple slot compaction/noop marker
            let _ = slot_idx;
        }
    }
}
