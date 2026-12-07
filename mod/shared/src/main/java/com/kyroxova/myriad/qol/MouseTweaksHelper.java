package com.kyroxova.myriad.qol;

import com.kyroxova.myriad.wire.WireTypes;
import java.util.ArrayList;
import java.util.List;

public final class MouseTweaksHelper {
    private MouseTweaksHelper() {}

    public static List<WireTypes.ContainerClickOp> bulkMoveMatching(
            List<WireTypes.ItemStackWire> slots,
            String targetItemId,
            WireTypes.KinematicsPolicy policy) {
        List<WireTypes.ContainerClickOp> ops = new ArrayList<>();
        for (WireTypes.ItemStackWire s : slots) {
            if (s.count > 0 && targetItemId.equals(s.itemId)) {
                ops.add(new WireTypes.ContainerClickOp(s.slot, 0, 1, policy.minClickIntervalMs + 10L));
            }
        }
        return ops;
    }

    public static int[] computeEvenSplit(int totalItems, int slotCount) {
        if (slotCount <= 0 || totalItems <= 0) {
            return new int[0];
        }
        int base = totalItems / slotCount;
        int rem = totalItems % slotCount;
        int[] out = new int[slotCount];
        for (int i = 0; i < slotCount; i++) {
            out[i] = base + (i < rem ? 1 : 0);
        }
        return out;
    }
}
