package dev.myriad.loader.fabric.live;

import dev.myriad.shared.qol.ChestSortPlanner;
import dev.myriad.shared.wire.WireTypes;
import it.unimi.dsi.fastutil.objects.Object2IntMap;
import net.minecraft.core.Holder;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.component.BundleContents;
import net.minecraft.world.item.component.ItemContainerContents;
import net.minecraft.world.item.enchantment.Enchantment;
import net.minecraft.world.item.enchantment.ItemEnchantments;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Extracts real 1.21.1 DataComponents (ENCHANTMENTS, STORED_ENCHANTMENTS, CONTAINER / Shulker boxes,
 * and BUNDLE_CONTENTS) into version-independent WireTypes & GUI JSON maps.
 */
public final class ItemComponentExtractor {
    private ItemComponentExtractor() {}

    public static List<WireTypes.EnchantEntry> extractEnchantments(ItemStack stack) {
        List<WireTypes.EnchantEntry> out = new ArrayList<>();
        ItemEnchantments ench = stack.getOrDefault(DataComponents.ENCHANTMENTS, ItemEnchantments.EMPTY);
        for (Object2IntMap.Entry<Holder<Enchantment>> e : ench.entrySet()) {
            out.add(new WireTypes.EnchantEntry(e.getKey().getRegisteredName(), e.getIntValue()));
        }
        ItemEnchantments stored = stack.getOrDefault(DataComponents.STORED_ENCHANTMENTS, ItemEnchantments.EMPTY);
        for (Object2IntMap.Entry<Holder<Enchantment>> e : stored.entrySet()) {
            out.add(new WireTypes.EnchantEntry(e.getKey().getRegisteredName(), e.getIntValue()));
        }
        return out;
    }

    public static List<WireTypes.NestedEntry> extractNestedItems(ItemStack stack) {
        List<WireTypes.NestedEntry> out = new ArrayList<>();
        ItemContainerContents container = stack.get(DataComponents.CONTAINER);
        if (container != null) {
            for (ItemStack inner : container.nonEmptyItems()) {
                if (!inner.isEmpty()) {
                    out.add(new WireTypes.NestedEntry(
                            BuiltInRegistries.ITEM.getKey(inner.getItem()).toString(),
                            inner.getCount()));
                }
            }
        }
        BundleContents bundle = stack.get(DataComponents.BUNDLE_CONTENTS);
        if (bundle != null) {
            for (ItemStack inner : bundle.items()) {
                if (!inner.isEmpty()) {
                    out.add(new WireTypes.NestedEntry(
                            BuiltInRegistries.ITEM.getKey(inner.getItem()).toString(),
                            inner.getCount()));
                }
            }
        }
        return out;
    }

    public static WireTypes.ItemStackWire toWireStack(short slot, ItemStack stack) {
        String id = BuiltInRegistries.ITEM.getKey(stack.getItem()).toString();
        return new WireTypes.ItemStackWire(
                slot,
                id,
                stack.getCount(),
                stack.getMaxStackSize(),
                stack.getDamageValue(),
                stack.getMaxDamage(),
                ChestSortPlanner.inferCategory(id),
                extractEnchantments(stack),
                extractNestedItems(stack));
    }

    public static List<Map<String, Object>> toJsonEnchantments(ItemStack stack) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (WireTypes.EnchantEntry e : extractEnchantments(stack)) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", e.id);
            m.put("level", e.level);
            out.add(m);
        }
        return out;
    }

    public static List<Map<String, Object>> toJsonNestedItems(ItemStack stack) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (WireTypes.NestedEntry n : extractNestedItems(stack)) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("item", n.id);
            m.put("count", n.count);
            out.add(m);
        }
        return out;
    }
}
