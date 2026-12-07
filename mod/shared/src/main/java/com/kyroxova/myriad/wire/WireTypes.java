package com.kyroxova.myriad.wire;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

public final class WireTypes {
    private WireTypes() {}

    public enum BodyKind {
        PROTOCOL(1),
        HEADLESS_MODDED_CLIENT(2),
        SERVER_FAKE_PLAYER(3),
        HUMAN_CLIENT(4),
        SERVER_PLUGIN(5);

        public final int code;

        BodyKind(int code) {
            this.code = code;
        }

        public static BodyKind fromCode(int code) throws IOException {
            for (BodyKind k : values()) {
                if (k.code == code) {
                    return k;
                }
            }
            throw new IOException("Invalid BodyKind code: " + code);
        }
    }

    public enum BlockFace {
        DOWN(0), UP(1), NORTH(2), SOUTH(3), WEST(4), EAST(5);

        public final int code;

        BlockFace(int code) {
            this.code = code;
        }

        public static BlockFace fromCode(int code) throws IOException {
            for (BlockFace f : values()) {
                if (f.code == code) {
                    return f;
                }
            }
            throw new IOException("Invalid BlockFace code: " + code);
        }
    }

    public static final class BlockTraits {
        public static final int AIR = 1 << 0;
        public static final int SOLID = 1 << 1;
        public static final int PASSABLE = 1 << 2;
        public static final int LIQUID_WATER = 1 << 3;
        public static final int HAZARD_LAVA = 1 << 4;
        public static final int HAZARD_FIRE = 1 << 5;
        public static final int CLIMBABLE = 1 << 6;
        public static final int CONTAINER = 1 << 7;
        public static final int MACHINE = 1 << 8;
        public static final int REDSTONE_WIRE = 1 << 9;
        public static final int ELEVATOR = 1 << 10;
        public static final int WAYSTONE = 1 << 11;
        public static final int PORTAL = 1 << 12;
        public static final int CREATE_BELT = 1 << 13;
        public static final int CROP = 1 << 14;
        public static final int LOG = 1 << 15;
        public static final int ORE_FORTUNE = 1 << 16;
        public static final int GRAVITY_BLOCK = 1 << 17;
        public static final int UNBREAKABLE = 1 << 18;

        private BlockTraits() {}
    }

    public static final class BlockPos {
        public final int x;
        public final int y;
        public final int z;

        public BlockPos(int x, int y, int z) {
            this.x = x;
            this.y = y;
            this.z = z;
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeI32(x);
            w.writeI32(y);
            w.writeI32(z);
        }

        public static BlockPos read(WireCodec.Reader r) throws IOException {
            return new BlockPos(r.readI32(), r.readI32(), r.readI32());
        }

        @Override
        public boolean equals(Object o) {
            if (!(o instanceof BlockPos)) return false;
            BlockPos other = (BlockPos) o;
            return x == other.x && y == other.y && z == other.z;
        }

        @Override
        public int hashCode() {
            return (x * 73856093) ^ (y * 19349663) ^ (z * 83492791);
        }

        @Override
        public String toString() {
            return "(" + x + "," + y + "," + z + ")";
        }
    }

    public static final class Vec3d {
        public final double x;
        public final double y;
        public final double z;

        public Vec3d(double x, double y, double z) {
            this.x = x;
            this.y = y;
            this.z = z;
        }

        public double distance(Vec3d o) {
            double dx = x - o.x;
            double dy = y - o.y;
            double dz = z - o.z;
            return Math.sqrt(dx * dx + dy * dy + dz * dz);
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeF64(x);
            w.writeF64(y);
            w.writeF64(z);
        }

        public static Vec3d read(WireCodec.Reader r) throws IOException {
            return new Vec3d(r.readF64(), r.readF64(), r.readF64());
        }
    }

    public static final class PaletteEntry {
        public final String blockId;
        public final long traits;
        public final long hardnessMillis;

        public PaletteEntry(String blockId, long traits, long hardnessMillis) {
            this.blockId = blockId;
            this.traits = traits;
            this.hardnessMillis = hardnessMillis;
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeString(blockId);
            w.writeU32(traits);
            w.writeU32(hardnessMillis);
        }

        public static PaletteEntry read(WireCodec.Reader r) throws IOException {
            return new PaletteEntry(r.readString(), r.readU32(), r.readU32());
        }
    }

    public static final class EnchantEntry {
        public final String id;
        public final int level;

        public EnchantEntry(String id, int level) {
            this.id = id;
            this.level = level;
        }
    }

    public static final class NestedEntry {
        public final String id;
        public final int count;

        public NestedEntry(String id, int count) {
            this.id = id;
            this.count = count;
        }
    }

    public static final class ItemStackWire {
        public final short slot;
        public final String itemId;
        public final int count;
        public final int maxCount;
        public final int damage;
        public final int maxDamage;
        public final String category;
        public final List<EnchantEntry> enchantments;
        public final List<NestedEntry> nestedItems;

        public ItemStackWire(
                short slot,
                String itemId,
                int count,
                int maxCount,
                int damage,
                int maxDamage,
                String category,
                List<EnchantEntry> enchantments,
                List<NestedEntry> nestedItems) {
            this.slot = slot;
            this.itemId = itemId;
            this.count = count;
            this.maxCount = maxCount;
            this.damage = damage;
            this.maxDamage = maxDamage;
            this.category = category;
            this.enchantments = enchantments == null
                    ? Collections.<EnchantEntry>emptyList()
                    : Collections.unmodifiableList(new ArrayList<>(enchantments));
            this.nestedItems = nestedItems == null
                    ? Collections.<NestedEntry>emptyList()
                    : Collections.unmodifiableList(new ArrayList<>(nestedItems));
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeI16(slot);
            w.writeString(itemId);
            w.writeVarInt(count);
            w.writeVarInt(maxCount);
            w.writeVarInt(damage);
            w.writeVarInt(maxDamage);
            w.writeString(category);
            w.writeVarInt(enchantments.size());
            for (EnchantEntry e : enchantments) {
                w.writeString(e.id);
                w.writeU16(e.level);
            }
            w.writeVarInt(nestedItems.size());
            for (NestedEntry n : nestedItems) {
                w.writeString(n.id);
                w.writeVarInt(n.count);
            }
        }

        public static ItemStackWire read(WireCodec.Reader r) throws IOException {
            short slot = r.readI16();
            String itemId = r.readString();
            int count = r.readVarInt();
            int maxCount = r.readVarInt();
            int damage = r.readVarInt();
            int maxDamage = r.readVarInt();
            String category = r.readString();
            int enchLen = Math.max(0, r.readVarInt());
            List<EnchantEntry> enchs = new ArrayList<>(enchLen);
            for (int i = 0; i < enchLen; i++) {
                enchs.add(new EnchantEntry(r.readString(), r.readU16()));
            }
            int nestedLen = Math.max(0, r.readVarInt());
            List<NestedEntry> nested = new ArrayList<>(nestedLen);
            for (int i = 0; i < nestedLen; i++) {
                nested.add(new NestedEntry(r.readString(), r.readVarInt()));
            }
            return new ItemStackWire(slot, itemId, count, maxCount, damage, maxDamage, category, enchs, nested);
        }
    }

    public static final class KinematicsPolicy {
        public final float maxYawDegPerTick;
        public final float maxPitchDegPerTick;
        public final float maxReach;
        public final boolean requireLos;
        public final long minClickIntervalMs;
        public final long clickJitterMs;

        public KinematicsPolicy(
                float maxYawDegPerTick,
                float maxPitchDegPerTick,
                float maxReach,
                boolean requireLos,
                long minClickIntervalMs,
                long clickJitterMs) {
            this.maxYawDegPerTick = maxYawDegPerTick;
            this.maxPitchDegPerTick = maxPitchDegPerTick;
            this.maxReach = maxReach;
            this.requireLos = requireLos;
            this.minClickIntervalMs = minClickIntervalMs;
            this.clickJitterMs = clickJitterMs;
        }

        public static KinematicsPolicy defaults() {
            return new KinematicsPolicy(18.0f, 14.0f, 4.5f, true, 85L, 35L);
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeF32(maxYawDegPerTick);
            w.writeF32(maxPitchDegPerTick);
            w.writeF32(maxReach);
            w.writeBool(requireLos);
            w.writeU32(minClickIntervalMs);
            w.writeU32(clickJitterMs);
        }

        public static KinematicsPolicy read(WireCodec.Reader r) throws IOException {
            return new KinematicsPolicy(
                    r.readF32(),
                    r.readF32(),
                    r.readF32(),
                    r.readBool(),
                    r.readU32(),
                    r.readU32());
        }
    }

    public static final class MovementKind {
        public static final int TRAVERSE = 0;
        public static final int ASCEND = 1;
        public static final int DESCEND = 2;
        public static final int DIAGONAL = 3;
        public static final int DOWNWARD = 4;
        public static final int FALL = 5;
        public static final int PILLAR = 6;
        public static final int PARKOUR = 7;
        public static final int SWIM = 8;
        public static final int ELEVATOR_HOP = 9;
        public static final int WAYSTONE_JUMP = 10;
        public static final int NETHER_PORTAL_CROSS = 11;
        public static final int CREATE_BELT_RIDE = 12;
        public static final int JETPACK_ASCEND = 13;
        public static final int ELYTRA_GLIDE = 14;
    }

    public static final class WaypointNode {
        public final BlockPos pos;
        public final int movementKind;
        public final float lookYaw;
        public final float lookPitch;
        public final BlockFace targetFace;

        public WaypointNode(
                BlockPos pos,
                int movementKind,
                float lookYaw,
                float lookPitch,
                BlockFace targetFace) {
            this.pos = pos;
            this.movementKind = movementKind;
            this.lookYaw = lookYaw;
            this.lookPitch = lookPitch;
            this.targetFace = targetFace;
        }

        public void write(WireCodec.Writer w) throws IOException {
            pos.write(w);
            w.writeU8(movementKind);
            w.writeF32(lookYaw);
            w.writeF32(lookPitch);
            if (targetFace != null) {
                w.writeBool(true);
                w.writeU8(targetFace.code);
            } else {
                w.writeBool(false);
            }
        }

        public static WaypointNode read(WireCodec.Reader r) throws IOException {
            BlockPos pos = BlockPos.read(r);
            int kind = r.readU8();
            float yaw = r.readF32();
            float pitch = r.readF32();
            BlockFace face = r.readBool() ? BlockFace.fromCode(r.readU8()) : null;
            return new WaypointNode(pos, kind, yaw, pitch, face);
        }
    }

    public static final class ContainerClickOp {
        public final short slot;
        public final int button;
        public final int clickMode;
        public final long delayMs;

        public ContainerClickOp(short slot, int button, int clickMode, long delayMs) {
            this.slot = slot;
            this.button = button;
            this.clickMode = clickMode;
            this.delayMs = delayMs;
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeI16(slot);
            w.writeU8(button);
            w.writeU8(clickMode);
            w.writeU32(delayMs);
        }

        public static ContainerClickOp read(WireCodec.Reader r) throws IOException {
            return new ContainerClickOp(r.readI16(), r.readU8(), r.readU8(), r.readU32());
        }
    }

    public static final class RecipeEntryWire {
        public final String recipeId;
        public final String machineType;
        public final List<NestedEntry> inputs;
        public final List<String> catalysts;
        public final List<NestedEntry> outputs;
        public final List<NestedEntry> byproducts;
        public final long energyPerTick;
        public final long durationTicks;

        public RecipeEntryWire(
                String recipeId,
                String machineType,
                List<NestedEntry> inputs,
                List<String> catalysts,
                List<NestedEntry> outputs,
                List<NestedEntry> byproducts,
                long energyPerTick,
                long durationTicks) {
            this.recipeId = recipeId;
            this.machineType = machineType;
            this.inputs = inputs;
            this.catalysts = catalysts;
            this.outputs = outputs;
            this.byproducts = byproducts;
            this.energyPerTick = energyPerTick;
            this.durationTicks = durationTicks;
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeString(recipeId);
            w.writeString(machineType);
            w.writeVarInt(inputs.size());
            for (NestedEntry e : inputs) {
                w.writeString(e.id);
                w.writeVarInt(e.count);
            }
            w.writeVarInt(catalysts.size());
            for (String c : catalysts) {
                w.writeString(c);
            }
            w.writeVarInt(outputs.size());
            for (NestedEntry e : outputs) {
                w.writeString(e.id);
                w.writeVarInt(e.count);
            }
            w.writeVarInt(byproducts.size());
            for (NestedEntry e : byproducts) {
                w.writeString(e.id);
                w.writeVarInt(e.count);
            }
            w.writeU32(energyPerTick);
            w.writeU32(durationTicks);
        }
    }

    public static final class HudZoneWire {
        public final String name;
        public final String kind;
        public final BlockPos min;
        public final BlockPos max;

        public HudZoneWire(String name, String kind, BlockPos min, BlockPos max) {
            this.name = name;
            this.kind = kind;
            this.min = min;
            this.max = max;
        }

        public static HudZoneWire read(WireCodec.Reader r) throws IOException {
            return new HudZoneWire(r.readString(), r.readString(), BlockPos.read(r), BlockPos.read(r));
        }
    }

    public static final class BotHudSummary {
        public final String name;
        public final Vec3d pos;
        public final String task;

        public BotHudSummary(String name, Vec3d pos, String task) {
            this.name = name;
            this.pos = pos;
            this.task = task;
        }
    }

    public static final class BlockStateRangeWire {
        public final int startId;
        public final int endId;
        public final String blockId;
        public final int traits;
        public final int hardnessMillis;

        public BlockStateRangeWire(int startId, int endId, String blockId, int traits, int hardnessMillis) {
            this.startId = startId;
            this.endId = endId;
            this.blockId = blockId;
            this.traits = traits;
            this.hardnessMillis = hardnessMillis;
        }

        public void write(WireCodec.Writer w) throws IOException {
            w.writeVarInt(startId);
            w.writeVarInt(endId);
            w.writeString(blockId);
            w.writeU32(traits & 0xFFFFFFFFL);
            w.writeI32(hardnessMillis);
        }
    }
}
