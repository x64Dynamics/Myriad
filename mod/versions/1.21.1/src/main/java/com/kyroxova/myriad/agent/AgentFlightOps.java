package com.kyroxova.myriad.agent;

import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.MoverType;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.phys.Vec3;

/**
 * Handles honest Elytra flight and firework rocket boosts only when an Elytra is present.
 */
public final class AgentFlightOps {
    private ItemStack stashedChestArmor = ItemStack.EMPTY;
    private int rocketBoostTicks = 0;
    private int rocketCooldownTicks = 0;

    public void tickTimers() {
        if (rocketBoostTicks > 0) rocketBoostTicks--;
        if (rocketCooldownTicks > 0) rocketCooldownTicks--;
    }

    public boolean hasStashedArmor() {
        return !stashedChestArmor.isEmpty();
    }

    public boolean startElytraFlight(SimulatedPlayer player, boolean boostWithRocket) {
        ItemStack chest = player.getItemBySlot(EquipmentSlot.CHEST);
        if (!chest.is(Items.ELYTRA)) {
            int foundSlot = -1;
            for (int i = 0; i < 36; i++) {
                if (player.getInventory().getItem(i).is(Items.ELYTRA)) {
                    foundSlot = i;
                    break;
                }
            }
            if (foundSlot < 0) {
                return false;
            }
            ItemStack elytra = player.getInventory().getItem(foundSlot).copy();
            if (!chest.isEmpty()) {
                stashedChestArmor = chest.copy();
            }
            player.getInventory().setItem(foundSlot, ItemStack.EMPTY);
            player.setItemSlot(EquipmentSlot.CHEST, elytra);
        }
        if (player.onGround()) {
            player.setPos(player.getX(), player.getY() + 0.65, player.getZ());
            player.setVelY(0.52);
            player.setDeltaMovement(player.getDeltaMovement().x, 0.52, player.getDeltaMovement().z);
            player.setOnGround(false);
        }
        player.startFallFlying();
        if (boostWithRocket && consumeOneRocketIfPresent(player)) {
            rocketBoostTicks = 18;
            rocketCooldownTicks = 20;
        }
        player.syncInventoryNow();
        player.broadcastEntityTransform();
        return true;
    }

    public void elytraSteer(SimulatedPlayer player, float yaw, float pitch, boolean boostRocket) {
        player.setLookAngles(yaw, pitch);
        if (!player.isFallFlying() && !player.onGround() && player.getItemBySlot(EquipmentSlot.CHEST).is(Items.ELYTRA)) {
            player.startFallFlying();
        }
        if (boostRocket && rocketCooldownTicks <= 0 && consumeOneRocketIfPresent(player)) {
            rocketBoostTicks = 16;
            rocketCooldownTicks = 20;
        }
        double yawRad = Math.toRadians(yaw);
        double pitchRad = Math.toRadians(pitch);
        double cosP = Math.cos(pitchRad);
        double lx = -Math.sin(yawRad) * cosP;
        double ly = -Math.sin(pitchRad);
        double lz = Math.cos(yawRad) * cosP;
        double speed = (rocketBoostTicks > 0) ? 1.15 : 0.72;
        Vec3 cur = player.getDeltaMovement();
        double nx = cur.x * 0.35 + lx * speed * 0.65;
        double ny = (rocketBoostTicks > 0)
                ? (cur.y * 0.3 + ly * speed * 0.7 + 0.05)
                : Math.max(-0.65, cur.y * 0.5 + ly * 0.45 - 0.03);
        double nz = cur.z * 0.35 + lz * speed * 0.65;
        player.setVelY(ny);
        player.setDeltaMovement(nx, ny, nz);
        player.hasImpulse = true;
        player.move(MoverType.SELF, new Vec3(nx, ny, nz));
        ((ServerLevel) player.level()).getChunkSource().move(player);
        if (player.onGround()) {
            player.stopFallFlying();
            restoreChestArmorAfterFlight(player);
        }
    }

    public void restoreChestArmorAfterFlight(SimulatedPlayer player) {
        if (stashedChestArmor.isEmpty()) return;
        ItemStack chest = player.getItemBySlot(EquipmentSlot.CHEST);
        if (chest.is(Items.ELYTRA)) {
            int free = player.getInventory().getFreeSlot();
            if (free >= 0) {
                player.getInventory().setItem(free, chest.copy());
            }
            player.setItemSlot(EquipmentSlot.CHEST, stashedChestArmor.copy());
            stashedChestArmor = ItemStack.EMPTY;
            player.syncInventoryNow();
        }
    }

    private static boolean consumeOneRocketIfPresent(SimulatedPlayer player) {
        for (int i = 0; i < 36; i++) {
            ItemStack st = player.getInventory().getItem(i);
            if (!st.isEmpty() && st.is(Items.FIREWORK_ROCKET)) {
                st.shrink(1);
                if (st.isEmpty()) player.getInventory().setItem(i, ItemStack.EMPTY);
                return true;
            }
        }
        return false;
    }

    public static Vec3 findSafeSpawnPos(ServerLevel level, double prefX, double prefY, double prefZ, String name) {
        int ox = Math.floorMod(name.hashCode(), 5) - 2;
        int oz = Math.floorMod(name.hashCode() * 31 + name.length(), 5) - 2;
        int baseX = (int) Math.floor(prefX) + ox;
        int baseZ = (int) Math.floor(prefZ) + oz;
        int refY = (int) Math.round(prefY);
        Vec3 bestPos = null;
        double bestScore = -Double.MAX_VALUE;
        for (int r = 0; r <= 6; r++) {
            for (int dx = -r; dx <= r; dx++) {
                for (int dz = -r; dz <= r; dz++) {
                    if (Math.max(Math.abs(dx), Math.abs(dz)) != r) continue;
                    int bx = baseX + dx;
                    int bz = baseZ + dz;
                    int hy = level.getHeight(net.minecraft.world.level.levelgen.Heightmap.Types.MOTION_BLOCKING_NO_LEAVES, bx, bz);
                    for (int cand = 0; cand <= 13; cand++) {
                        int y = (cand == 0) ? hy : (refY + 6 - (cand - 1));
                        if (!isSafeStandSpot(level, bx, y, bz)) continue;
                        double d2 = (bx + 0.5 - prefX) * (bx + 0.5 - prefX)
                                + (y - prefY) * (y - prefY) * 1.5
                                + (bz + 0.5 - prefZ) * (bz + 0.5 - prefZ);
                        double score = (level.canSeeSky(new BlockPos(bx, y + 1, bz)) ? 1000.0 : 0.0) - d2;
                        if (score > bestScore) { bestScore = score; bestPos = new Vec3(bx + 0.5, y, bz + 0.5); }
                    }
                }
            }
            if (bestPos != null && bestScore > 900.0) break;
        }
        return bestPos != null ? bestPos : new Vec3(prefX, prefY, prefZ);
    }

    private static boolean isSafeStandSpot(ServerLevel level, int bx, int y, int bz) {
        if (y <= level.getMinBuildHeight() + 1 || y >= level.getMaxBuildHeight() - 3) return false;
        BlockPos gPos = new BlockPos(bx, y - 1, bz);
        var ground = level.getBlockState(gPos);
        if (ground.getCollisionShape(level, gPos).isEmpty() || !ground.getFluidState().isEmpty()) return false;
        for (int dy = 0; dy <= 2; dy++) {
            BlockPos bPos = new BlockPos(bx, y + dy, bz);
            var bs = level.getBlockState(bPos);
            if (!bs.getCollisionShape(level, bPos).isEmpty() || !bs.getFluidState().isEmpty()) return false;
        }
        return true;
    }
}
