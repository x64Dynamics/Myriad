package dev.myriad.shared.motor;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.List;

public final class PacedContainerDriver {
    private static final class ScheduledClick {
        final int containerId;
        final WireTypes.ContainerClickOp op;
        final long readyAtMs;

        ScheduledClick(int containerId, WireTypes.ContainerClickOp op, long readyAtMs) {
            this.containerId = containerId;
            this.op = op;
            this.readyAtMs = readyAtMs;
        }
    }

    private final Deque<ScheduledClick> queue = new ArrayDeque<>();
    private long lastClickMs = 0L;

    public void enqueue(
            int containerId,
            List<WireTypes.ContainerClickOp> ops,
            long nowMs,
            WireTypes.KinematicsPolicy policy) {
        long cursor = Math.max(nowMs, lastClickMs) + policy.minClickIntervalMs;
        for (WireTypes.ContainerClickOp op : ops) {
            long delay = Math.max(op.delayMs, policy.minClickIntervalMs);
            queue.offerLast(new ScheduledClick(containerId, op, cursor));
            cursor += delay;
        }
    }

    public int tick(MyriadPlatforms.ContainerPlatform containers, long nowMs) {
        int executed = 0;
        ScheduledClick head = queue.peekFirst();
        if (head != null && nowMs >= head.readyAtMs) {
            queue.pollFirst();
            containers.executeClick(head.containerId, head.op);
            lastClickMs = nowMs;
            executed++;
        }
        return executed;
    }

    public int pendingCount() {
        return queue.size();
    }
}
