package com.kyroxova.myriad.agent;

import com.kyroxova.myriad.ItemComponents;
import com.kyroxova.myriad.wire.BrainSocketClient;
import com.kyroxova.myriad.wire.MiniJson;
import com.kyroxova.myriad.wire.WireMessage;
import com.kyroxova.myriad.wire.WireTypes;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.monster.Monster;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.crafting.RecipeType;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.ChestBlock;
import net.minecraft.world.level.block.CropBlock;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Survival action helpers for SimulatedPlayer (block gathering, crafting, drops, combat, chunks).
 */
public final class AgentActions {
    private AgentActions() {}

    public static Map<String, Object> gatherNearest(SimulatedPlayer bot, Map<String, Object> payload) {
        String query = MiniJson.getString(payload, "query", "log").toLowerCase(Locale.ROOT);
        int radius = Math.max(4, Math.min(32, MiniJson.getInt(payload, "radius", 24)));
        boolean mineIfInReach = MiniJson.getBoolean(payload, "mineIfInReach", false);
        ServerLevel level = bot.serverLevel();
        int bx = (int) Math.floor(bot.getX());
        int by = (int) Math.floor(bot.getY());
        int bz = (int) Math.floor(bot.getZ());

        boolean specificLog = query.endsWith("_log") && !query.equals("_log");
        BlockPos best = null;
        String bestId = "";
        double bestDistSq = Double.MAX_VALUE;
        BlockPos fallbackLog = null;
        String fallbackLogId = "";
        double fallbackDistSq = Double.MAX_VALUE;
        BlockPos.MutableBlockPos m = new BlockPos.MutableBlockPos();

        for (int dy = -6; dy <= 10; dy++) {
            for (int dx = -radius; dx <= radius; dx++) {
                for (int dz = -radius; dz <= radius; dz++) {
                    m.set(bx + dx, by + dy, bz + dz);
                    BlockState st = level.getBlockState(m);
                    if (st.isAir() || st.getDestroySpeed(level, m) < 0f) continue;
                    String id = BuiltInRegistries.BLOCK.getKey(st.getBlock()).toString().toLowerCase(Locale.ROOT);
                    if (blockMatchesQuery(id, query)) {
                        double d2 = dx * dx + dy * dy + dz * dz;
                        if (d2 < bestDistSq) { bestDistSq = d2; best = m.immutable(); bestId = id; }
                    } else if (specificLog && (id.contains("_log") || id.contains("_stem"))) {
                        double d2 = dx * dx + dy * dy + dz * dz;
                        if (d2 < fallbackDistSq) { fallbackDistSq = d2; fallbackLog = m.immutable(); fallbackLogId = id; }
                    }
                }
            }
        }
        if (best == null && fallbackLog != null) {
            best = fallbackLog; bestId = fallbackLogId; bestDistSq = fallbackDistSq;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        if (best == null) {
            out.put("ok", false); out.put("found", false); out.put("query", query);
            return out;
        }
        out.put("ok", true); out.put("found", true);
        out.put("x", best.getX()); out.put("y", best.getY()); out.put("z", best.getZ());
        out.put("block_id", bestId); out.put("distance", Math.sqrt(bestDistSq));
        if (mineIfInReach && bestDistSq <= 25.0) {
            bot.lookAtPoint(best.getX() + 0.5, best.getY() + 0.5, best.getZ() + 0.5);
            bot.swing(InteractionHand.MAIN_HAND, true);
            out.put("mined", bot.gameMode.destroyBlock(best));
            bot.syncInventoryNow();
        }
        return out;
    }

    public static boolean blockMatchesQuery(String blockId, String query) {
        String q = query.replace("minecraft:", "").toLowerCase(Locale.ROOT).trim();
        if (q.equals("wood") || q.equals("log") || q.equals("logs") || q.equals("tree") || q.equals("trees")) {
            return blockId.contains("_log") || blockId.contains("_stem") || blockId.contains("wood");
        }
        if (q.equals("iron") || q.equals("iron_ingot") || q.equals("raw_iron")) return blockId.contains("iron_ore");
        if (q.equals("coal") || q.equals("fuel")) return blockId.contains("coal_ore");
        if (q.equals("diamond") || q.equals("diamonds")) return blockId.contains("diamond_ore");
        if (q.equals("gold") || q.equals("gold_ingot")) return blockId.contains("gold_ore");
        if (q.equals("copper")) return blockId.contains("copper_ore");
        if (q.equals("cobble") || q.equals("cobblestone") || q.equals("stone")) {
            return blockId.equals("minecraft:stone") || blockId.equals("minecraft:cobblestone") || blockId.equals("minecraft:deepslate");
        }
        if (q.equals("sand")) return blockId.contains("sand") && !blockId.contains("sandstone");
        if (q.equals("dirt")) return blockId.equals("minecraft:dirt") || blockId.equals("minecraft:grass_block");
        return blockId.contains(q);
    }

    public static Map<String, Object> proceduralCraft(SimulatedPlayer bot, MinecraftServer server, Map<String, Object> payload) {
        String wantedRaw = MiniJson.getString(payload, "item", "").toLowerCase(Locale.ROOT);
        int targetQty = Math.max(1, Math.min(64, MiniJson.getInt(payload, "qty", 1)));
        int crafted = 0;
        for (int attempt = 0; attempt < 3 && crafted < targetQty; attempt++) {
            for (RecipeHolder<?> holder : server.getRecipeManager().getRecipes()) {
                Recipe<?> recipe = holder.value();
                if (recipe.getType() != RecipeType.CRAFTING) continue;
                ItemStack resStack = recipe.getResultItem(server.registryAccess());
                if (resStack.isEmpty()) continue;
                String resId = BuiltInRegistries.ITEM.getKey(resStack.getItem()).toString().toLowerCase(Locale.ROOT);
                String stripped = wantedRaw.replace("minecraft:", "");
                if (!resId.equals(wantedRaw) && !resId.endsWith(":" + stripped) && !resId.contains(stripped)) continue;
                while (crafted < targetQty && tryConsumeIngredientsAndCraft(bot, recipe, resStack)) {
                    crafted += resStack.getCount();
                }
                if (crafted >= targetQty) break;
            }
            if (crafted == 0) {
                tryCraftIntermediate(bot, server, "planks");
                tryCraftIntermediate(bot, server, "stick");
            }
        }
        bot.swing(InteractionHand.MAIN_HAND, true);
        bot.syncInventoryNow();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", crafted > 0);
        out.put("crafted", crafted);
        out.put("item", wantedRaw);
        return out;
    }

    private static void tryCraftIntermediate(SimulatedPlayer bot, MinecraftServer server, String substr) {
        for (RecipeHolder<?> holder : server.getRecipeManager().getRecipes()) {
            Recipe<?> r = holder.value();
            if (r.getType() != RecipeType.CRAFTING) continue;
            ItemStack st = r.getResultItem(server.registryAccess());
            if (BuiltInRegistries.ITEM.getKey(st.getItem()).toString().contains(substr)) {
                if (tryConsumeIngredientsAndCraft(bot, r, st)) return;
            }
        }
    }

    private static boolean tryConsumeIngredientsAndCraft(SimulatedPlayer bot, Recipe<?> recipe, ItemStack templateOutput) {
        List<Ingredient> ings = recipe.getIngredients();
        if (ings.isEmpty()) return false;
        int[] take = new int[bot.getInventory().getContainerSize()];
        for (Ingredient ing : ings) {
            if (ing.isEmpty()) continue;
            boolean matched = false;
            for (int i = 0; i < bot.getInventory().getContainerSize(); i++) {
                ItemStack invStack = bot.getInventory().getItem(i);
                if (!invStack.isEmpty() && invStack.getCount() > take[i] && ing.test(invStack)) {
                    take[i]++;
                    matched = true;
                    break;
                }
            }
            if (!matched) return false;
        }
        for (int i = 0; i < take.length; i++) {
            if (take[i] > 0) bot.getInventory().removeItem(i, take[i]);
        }
        ItemStack out = templateOutput.copy();
        if (!bot.getInventory().add(out)) bot.drop(out, false, true);
        return true;
    }

    public static Map<String, Object> dropToPlayer(SimulatedPlayer bot, Map<String, Object> payload) {
        String playerName = MiniJson.getString(payload, "player", "");
        String filter = MiniJson.getString(payload, "item", "").toLowerCase(Locale.ROOT).replace("minecraft:", "");
        int maxQty = MiniJson.getInt(payload, "qty", 64);
        ServerPlayer targetPlayer = bot.findOnlineHumanPlayer(playerName);
        if (targetPlayer != null) bot.lookAtPoint(targetPlayer.getX(), targetPlayer.getEyeY(), targetPlayer.getZ());

        int dropped = 0;
        for (int i = 0; i < bot.getInventory().getContainerSize() && dropped < maxQty; i++) {
            ItemStack st = bot.getInventory().getItem(i);
            if (st.isEmpty()) continue;
            String id = BuiltInRegistries.ITEM.getKey(st.getItem()).toString().toLowerCase(Locale.ROOT);
            if (!filter.isEmpty() && !id.contains(filter)) continue;
            if (filter.isEmpty() && (i == 0 || id.contains("pickaxe") || id.contains("sword") || id.contains("axe") || id.contains("cooked_beef"))) continue;
            int take = Math.min(st.getCount(), maxQty - dropped);
            ItemStack toss = bot.getInventory().removeItem(i, take);
            if (!toss.isEmpty()) { bot.drop(toss, false, true); dropped += toss.getCount(); }
        }
        bot.swing(InteractionHand.MAIN_HAND, true);
        bot.syncInventoryNow();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", dropped > 0);
        out.put("dropped", dropped);
        return out;
    }

    public static Map<String, Object> attackNearestHostile(SimulatedPlayer bot, Map<String, Object> payload) {
        double radius = Math.max(3.0, Math.min(20.0, MiniJson.getDouble(payload, "radius", 10.0)));
        AABB box = bot.getBoundingBox().inflate(radius);
        Monster nearest = null;
        double bestDistSq = Double.MAX_VALUE;
        for (Monster m : bot.serverLevel().getEntitiesOfClass(Monster.class, box)) {
            if (!m.isAlive()) continue;
            double d2 = bot.distanceToSqr(m);
            if (d2 < bestDistSq) { bestDistSq = d2; nearest = m; }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        if (nearest == null) { out.put("ok", true); out.put("hostile_found", false); return out; }
        bot.lookAtPoint(nearest.getX(), nearest.getEyeY(), nearest.getZ());
        out.put("ok", true); out.put("hostile_found", true);
        out.put("mob_type", BuiltInRegistries.ENTITY_TYPE.getKey(nearest.getType()).toString());
        out.put("x", nearest.getX()); out.put("y", nearest.getY()); out.put("z", nearest.getZ());
        out.put("distance", Math.sqrt(bestDistSq));
        if (bestDistSq <= 16.0) {
            bot.swing(InteractionHand.MAIN_HAND, true);
            bot.attack(nearest);
            out.put("attacked", true);
        }
        return out;
    }

    public static boolean eatBestFoodIfNeeded(SimulatedPlayer bot) {
        if (bot.getFoodData().getFoodLevel() >= 18 && bot.getHealth() >= 18.0f) return false;
        for (int i = 0; i < bot.getInventory().getContainerSize(); i++) {
            ItemStack st = bot.getInventory().getItem(i);
            if (st.isEmpty()) continue;
            FoodProperties food = st.get(DataComponents.FOOD);
            if (food != null) {
                bot.getFoodData().eat(food);
                st.shrink(1);
                bot.swing(InteractionHand.MAIN_HAND, true);
                bot.heal(2.0f);
                return true;
            }
        }
        return false;
    }

    public static void streamNearbyChunks(SimulatedPlayer bot, BrainSocketClient wireClient, int radiusChunks) {
        if (!wireClient.isConnected()) return;
        ServerLevel level = bot.serverLevel();
        String dim = level.dimension().location().toString();
        int baseCx = Math.floorDiv((int) Math.floor(bot.getX()), 16);
        int baseCy = Math.floorDiv((int) Math.floor(bot.getY()), 16);
        int baseCz = Math.floorDiv((int) Math.floor(bot.getZ()), 16);
        int minCy = Math.max(level.getMinSection(), baseCy - 1);
        int maxCy = Math.min(level.getMaxSection() - 1, baseCy + 2);
        BlockPos.MutableBlockPos mpos = new BlockPos.MutableBlockPos();

        for (int dcx = -radiusChunks; dcx <= radiusChunks; dcx++) {
            for (int dcz = -radiusChunks; dcz <= radiusChunks; dcz++) {
                for (int cy = minCy; cy <= maxCy; cy++) {
                    int cx = baseCx + dcx;
                    int cz = baseCz + dcz;
                    List<WireTypes.PaletteEntry> palette = new ArrayList<>();
                    Map<BlockState, Integer> stateToIdx = new LinkedHashMap<>();
                    int[] indices = new int[4096];
                    int ox = cx << 4, oy = cy << 4, oz = cz << 4;
                    for (int ly = 0; ly < 16; ly++) {
                        for (int lz = 0; lz < 16; lz++) {
                            for (int lx = 0; lx < 16; lx++) {
                                mpos.set(ox + lx, oy + ly, oz + lz);
                                BlockState st = level.getBlockState(mpos);
                                Integer idx = stateToIdx.get(st);
                                if (idx == null) {
                                    idx = palette.size();
                                    stateToIdx.put(st, idx);
                                    String blockId = BuiltInRegistries.BLOCK.getKey(st.getBlock()).toString();
                                    palette.add(new WireTypes.PaletteEntry(
                                            blockId, inferBlockTraits(st, level, mpos),
                                            (long) Math.max(0f, st.getDestroySpeed(level, mpos)) * 1000L));
                                }
                                indices[(ly << 8) | (lz << 4) | lx] = idx;
                            }
                        }
                    }
                    try { wireClient.send(new WireMessage.ChunkSectionDelta(dim, cx, cy, cz, palette, indices)); }
                    catch (IOException ignored) {}
                }
            }
        }
    }

    public static Map<String, Object> buildGuiSnapshot(SimulatedPlayer bot) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("screen_class", bot.containerMenu == bot.inventoryMenu ? "ServerPlayerInventory" : "ServerContainerMenu");
        out.put("container_id", bot.containerMenu.containerId);
        List<Map<String, Object>> slots = new ArrayList<>();
        for (Slot s : bot.containerMenu.slots) {
            if (!s.getItem().isEmpty()) {
                Map<String, Object> sm = new LinkedHashMap<>();
                sm.put("index", s.index);
                sm.put("item", BuiltInRegistries.ITEM.getKey(s.getItem().getItem()).toString());
                sm.put("count", s.getItem().getCount());
                sm.put("enchantments", ItemComponents.toJsonEnchantments(s.getItem()));
                sm.put("nested_items", ItemComponents.toJsonNestedItems(s.getItem()));
                slots.add(sm);
            }
        }
        out.put("slots", slots);
        out.put("widgets", Collections.emptyList());
        return out;
    }

    public static long inferBlockTraits(BlockState st, ServerLevel level, BlockPos pos) {
        if (st.isAir()) return WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        long t = !st.getCollisionShape(level, pos).isEmpty() ? WireTypes.BlockTraits.SOLID : WireTypes.BlockTraits.PASSABLE;
        if (st.is(Blocks.WATER)) t |= WireTypes.BlockTraits.LIQUID_WATER;
        if (st.is(Blocks.LAVA)) t |= WireTypes.BlockTraits.HAZARD_LAVA;
        if (st.is(Blocks.FIRE) || st.is(Blocks.SOUL_FIRE)) t |= WireTypes.BlockTraits.HAZARD_FIRE;
        if (st.is(Blocks.LADDER) || st.is(Blocks.VINE)) t |= WireTypes.BlockTraits.CLIMBABLE;
        if (st.getBlock() instanceof ChestBlock || level.getBlockEntity(pos) != null) t |= WireTypes.BlockTraits.CONTAINER;
        if (st.getBlock() instanceof CropBlock) t |= WireTypes.BlockTraits.CROP;
        if (st.getDestroySpeed(level, pos) < 0f) t |= WireTypes.BlockTraits.UNBREAKABLE;
        if (st.getBlock() instanceof DoorBlock) t |= WireTypes.BlockTraits.PASSABLE;
        return t;
    }

    public static Direction toDirection(WireTypes.BlockFace face) {
        if (face == null) return Direction.UP;
        switch (face) {
            case DOWN: return Direction.DOWN;
            case NORTH: return Direction.NORTH;
            case SOUTH: return Direction.SOUTH;
            case WEST: return Direction.WEST;
            case EAST: return Direction.EAST;
            default: return Direction.UP;
        }
    }
}
