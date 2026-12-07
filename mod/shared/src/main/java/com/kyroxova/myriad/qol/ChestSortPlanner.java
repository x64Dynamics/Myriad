package com.kyroxova.myriad.qol;

import com.kyroxova.myriad.wire.WireTypes;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public final class ChestSortPlanner {
    public enum SortMode {
        BY_CATEGORY,
        BY_MOD,
        ALPHABETICAL,
        BY_COUNT
    }

    private ChestSortPlanner() {}

    public static String inferCategory(String itemId) {
        if (itemId == null) return "misc";
        if (itemId.contains("pickaxe") || itemId.contains("sword") || itemId.contains("axe") || itemId.contains("wrench")) return "tools_weapons";
        if (itemId.contains("ore") || itemId.contains("ingot") || itemId.contains("dust") || itemId.contains("plate")) return "ores_metals";
        if (itemId.contains("redstone") || itemId.contains("repeater") || itemId.contains("comparator") || itemId.contains("hopper")) return "redstone";
        if (itemId.contains("circuit") || itemId.contains("machine") || itemId.contains("cable")) return "tech_machines";
        if (itemId.contains("beef") || itemId.contains("bread") || itemId.contains("wheat") || itemId.contains("seed")) return "food_farming";
        if (itemId.contains("stone") || itemId.contains("oak") || itemId.contains("plank") || itemId.contains("glass")) return "building";
        return "misc";
    }

    public static List<WireTypes.ItemStackWire> mergeAndSort(
            List<WireTypes.ItemStackWire> slots,
            final SortMode mode) {
        Map<String, Integer> counts = new LinkedHashMap<>();
        Map<String, WireTypes.ItemStackWire> protos = new LinkedHashMap<>();
        for (WireTypes.ItemStackWire s : slots) {
            if (s.count <= 0 || "minecraft:air".equals(s.itemId)) continue;
            String key = s.itemId + ":" + s.damage + ":" + s.enchantments.size();
            Integer prev = counts.get(key);
            counts.put(key, (prev == null ? 0 : prev.intValue()) + s.count);
            if (!protos.containsKey(key)) {
                protos.put(key, s);
            }
        }

        List<WireTypes.ItemStackWire> out = new ArrayList<>();
        for (Map.Entry<String, Integer> entry : counts.entrySet()) {
            WireTypes.ItemStackWire proto = protos.get(entry.getKey());
            int rem = entry.getValue().intValue();
            int cap = Math.max(1, proto.maxCount);
            while (rem > 0) {
                int take = Math.min(rem, cap);
                String cat = ("misc".equals(proto.category) || proto.category.isEmpty())
                        ? inferCategory(proto.itemId)
                        : proto.category;
                out.add(new WireTypes.ItemStackWire(
                        (short) 0,
                        proto.itemId,
                        take,
                        cap,
                        proto.damage,
                        proto.maxDamage,
                        cat,
                        proto.enchantments,
                        proto.nestedItems));
                rem -= take;
            }
        }

        Collections.sort(out, new Comparator<WireTypes.ItemStackWire>() {
            @Override
            public int compare(WireTypes.ItemStackWire a, WireTypes.ItemStackWire b) {
                switch (mode) {
                    case BY_MOD:
                        int m = modOf(a.itemId).compareTo(modOf(b.itemId));
                        return m != 0 ? m : a.itemId.compareTo(b.itemId);
                    case ALPHABETICAL:
                        int n = a.itemId.compareTo(b.itemId);
                        return n != 0 ? n : Integer.compare(b.count, a.count);
                    case BY_COUNT:
                        int c = Integer.compare(b.count, a.count);
                        return c != 0 ? c : a.itemId.compareTo(b.itemId);
                    case BY_CATEGORY:
                    default:
                        int cat = a.category.compareTo(b.category);
                        return cat != 0 ? cat : a.itemId.compareTo(b.itemId);
                }
            }
        });

        List<WireTypes.ItemStackWire> indexed = new ArrayList<>(out.size());
        for (int i = 0; i < out.size(); i++) {
            WireTypes.ItemStackWire s = out.get(i);
            indexed.add(new WireTypes.ItemStackWire(
                    (short) i, s.itemId, s.count, s.maxCount, s.damage, s.maxDamage,
                    s.category, s.enchantments, s.nestedItems));
        }
        return indexed;
    }

    public static List<WireTypes.ContainerClickOp> buildSortOps(
            List<WireTypes.ItemStackWire> sorted,
            WireTypes.KinematicsPolicy policy) {
        List<WireTypes.ContainerClickOp> ops = new ArrayList<>(sorted.size());
        long delay = policy.minClickIntervalMs + (policy.clickJitterMs / 2);
        for (int i = 0; i < sorted.size(); i++) {
            ops.add(new WireTypes.ContainerClickOp((short) i, 0, 0, delay));
        }
        return ops;
    }

    private static String modOf(String id) {
        int idx = id.indexOf(':');
        return idx >= 0 ? id.substring(0, idx) : "minecraft";
    }
}
