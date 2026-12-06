package dev.myriad.versions.v1_21_1;

import dev.myriad.shared.wire.WireTypes;
import java.util.Collections;
import java.util.List;

/**
 * Thin 1.21.1+ NeoForge/Fabric adapter mapping DataComponentMap (minecraft:container / enchantments)
 * and RecipeHolder records into shared WireTypes.
 */
public final class V1_21_1Adapter {
    public String getMinecraftVersion() {
        return "1.21.1";
    }

    public WireTypes.ItemStackWire fromDataComponents(
            short slot,
            String itemId,
            int count,
            int damage,
            int maxDamage,
            List<WireTypes.EnchantEntry> enchantComponent,
            List<WireTypes.NestedEntry> containerComponent) {
        return new WireTypes.ItemStackWire(
                slot, itemId, count, 64, damage, maxDamage,
                containerComponent.isEmpty() ? "misc" : "storage",
                enchantComponent, containerComponent);
    }

    public WireTypes.PaletteEntry mapBlock(String blockId, float hardness) {
        int traits = "minecraft:air".equals(blockId)
                ? (WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE)
                : WireTypes.BlockTraits.SOLID;
        return new WireTypes.PaletteEntry(blockId, traits, (long) (hardness * 1000.0f));
    }

    public List<String> componentKeysSupported() {
        return Collections.unmodifiableList(
                java.util.Arrays.asList("minecraft:container", "minecraft:enchantments", "minecraft:bundle_contents"));
    }
}
