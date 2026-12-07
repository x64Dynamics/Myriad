package com.kyroxova.myriad.wire;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

public final class WireMessage {
    public static final int OP_HELLO = 0x0001;
    public static final int OP_WELCOME = 0x0002;
    public static final int OP_HEARTBEAT = 0x0003;
    public static final int OP_HEARTBEAT_ACK = 0x0004;
    public static final int OP_BOT_TELEMETRY = 0x0005;
    public static final int OP_CHUNK_SECTION_DELTA = 0x0006;
    public static final int OP_BLOCK_UPDATE = 0x0007;
    public static final int OP_INVENTORY_SNAPSHOT = 0x0009;
    public static final int OP_CHAT_INBOUND = 0x000A;
    public static final int OP_REGISTRY_CATALOG_BATCH = 0x000B;
    public static final int OP_RECIPE_BATCH = 0x000C;
    public static final int OP_ACTION_ACK = 0x000F;
    public static final int OP_SET_WAYPOINT_PATH = 0x0011;
    public static final int OP_MOTOR_COMMAND = 0x0012;
    public static final int OP_CONTAINER_CLICK_BATCH = 0x0013;
    public static final int OP_SEND_CHAT_OUT = 0x0014;
    public static final int OP_HUD_OVERLAY_UPDATE = 0x0015;
    public static final int OP_UNIVERSAL_COMMAND = 0x0016;
    public static final int OP_UNIVERSAL_STATE = 0x0017;
    public static final int OP_VIDEO_FRAME = 0x0018;
    public static final int OP_BLOCK_STATE_MAP = 0x0019;

    private WireMessage() {}

    public interface Msg {
        int opcode();
        byte[] encodePayload() throws IOException;
    }

    public static final class Hello implements Msg {
        public final String botId;
        public final String botName;
        public final WireTypes.BodyKind bodyKind;
        public final String mcVersion;
        public final String loader;
        public final String rolePreset;
        public final List<String> capabilities;

        public Hello(
                String botId,
                String botName,
                WireTypes.BodyKind bodyKind,
                String mcVersion,
                String loader,
                String rolePreset,
                List<String> capabilities) {
            this.botId = botId;
            this.botName = botName;
            this.bodyKind = bodyKind;
            this.mcVersion = mcVersion;
            this.loader = loader;
            this.rolePreset = rolePreset;
            this.capabilities = capabilities;
        }

        @Override public int opcode() { return OP_HELLO; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(botId);
            w.writeString(botName);
            w.writeU8(bodyKind.code);
            w.writeString(mcVersion);
            w.writeString(loader);
            w.writeString(rolePreset);
            w.writeVarInt(capabilities.size());
            for (String c : capabilities) {
                w.writeString(c);
            }
            return w.toByteArray();
        }

        public static Hello decode(WireCodec.Reader r) throws IOException {
            String botId = r.readString();
            String botName = r.readString();
            WireTypes.BodyKind bk = WireTypes.BodyKind.fromCode(r.readU8());
            String ver = r.readString();
            String loader = r.readString();
            String role = r.readString();
            int len = Math.max(0, r.readVarInt());
            List<String> caps = new ArrayList<>(len);
            for (int i = 0; i < len; i++) {
                caps.add(r.readString());
            }
            return new Hello(botId, botName, bk, ver, loader, role, caps);
        }
    }

    public static final class Welcome implements Msg {
        public final String sessionId;
        public final String autonomyProfile;
        public final WireTypes.KinematicsPolicy kinematics;

        public Welcome(String sessionId, String autonomyProfile, WireTypes.KinematicsPolicy kinematics) {
            this.sessionId = sessionId;
            this.autonomyProfile = autonomyProfile;
            this.kinematics = kinematics;
        }

        @Override public int opcode() { return OP_WELCOME; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(sessionId);
            w.writeString(autonomyProfile);
            kinematics.write(w);
            return w.toByteArray();
        }

        public static Welcome decode(WireCodec.Reader r) throws IOException {
            return new Welcome(r.readString(), r.readString(), WireTypes.KinematicsPolicy.read(r));
        }
    }

    public static final class BotTelemetry implements Msg {
        public final String botId;
        public final String dimension;
        public final WireTypes.Vec3d pos;
        public final WireTypes.Vec3d vel;
        public final float yaw;
        public final float pitch;
        public final float health;
        public final int food;
        public final int selectedSlot;
        public final String activeTask;

        public BotTelemetry(
                String botId,
                String dimension,
                WireTypes.Vec3d pos,
                WireTypes.Vec3d vel,
                float yaw,
                float pitch,
                float health,
                int food,
                int selectedSlot,
                String activeTask) {
            this.botId = botId;
            this.dimension = dimension;
            this.pos = pos;
            this.vel = vel;
            this.yaw = yaw;
            this.pitch = pitch;
            this.health = health;
            this.food = food;
            this.selectedSlot = selectedSlot;
            this.activeTask = activeTask;
        }

        @Override public int opcode() { return OP_BOT_TELEMETRY; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(botId);
            w.writeString(dimension);
            pos.write(w);
            vel.write(w);
            w.writeF32(yaw);
            w.writeF32(pitch);
            w.writeF32(health);
            w.writeU16(food);
            w.writeU8(selectedSlot);
            w.writeOptString(activeTask);
            return w.toByteArray();
        }
    }

    public static final class ChunkSectionDelta implements Msg {
        public final String dimension;
        public final int cx;
        public final int cy;
        public final int cz;
        public final List<WireTypes.PaletteEntry> palette;
        public final int[] indices;

        public ChunkSectionDelta(
                String dimension,
                int cx,
                int cy,
                int cz,
                List<WireTypes.PaletteEntry> palette,
                int[] indices) {
            this.dimension = dimension;
            this.cx = cx;
            this.cy = cy;
            this.cz = cz;
            this.palette = palette;
            this.indices = indices;
        }

        @Override public int opcode() { return OP_CHUNK_SECTION_DELTA; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(dimension);
            w.writeI32(cx);
            w.writeI32(cy);
            w.writeI32(cz);
            w.writeVarInt(palette.size());
            for (WireTypes.PaletteEntry p : palette) {
                p.write(w);
            }
            w.writeVarInt(indices.length);
            for (int idx : indices) {
                w.writeU16(idx);
            }
            return w.toByteArray();
        }
    }

    public static final class InventorySnapshot implements Msg {
        public final String botId;
        public final int containerId;
        public final String containerTitle;
        public final List<WireTypes.ItemStackWire> playerSlots;
        public final List<WireTypes.ItemStackWire> containerSlots;

        public InventorySnapshot(
                String botId,
                int containerId,
                String containerTitle,
                List<WireTypes.ItemStackWire> playerSlots,
                List<WireTypes.ItemStackWire> containerSlots) {
            this.botId = botId;
            this.containerId = containerId;
            this.containerTitle = containerTitle;
            this.playerSlots = playerSlots;
            this.containerSlots = containerSlots;
        }

        @Override public int opcode() { return OP_INVENTORY_SNAPSHOT; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(botId);
            w.writeI32(containerId);
            w.writeOptString(containerTitle);
            w.writeVarInt(playerSlots.size());
            for (WireTypes.ItemStackWire s : playerSlots) s.write(w);
            w.writeVarInt(containerSlots.size());
            for (WireTypes.ItemStackWire s : containerSlots) s.write(w);
            return w.toByteArray();
        }

        public static InventorySnapshot decode(WireCodec.Reader r) throws IOException {
            String botId = r.readString();
            int cid = r.readI32();
            String title = r.readOptString();
            int pLen = Math.max(0, r.readVarInt());
            List<WireTypes.ItemStackWire> pSlots = new ArrayList<>(pLen);
            for (int i = 0; i < pLen; i++) pSlots.add(WireTypes.ItemStackWire.read(r));
            int cLen = Math.max(0, r.readVarInt());
            List<WireTypes.ItemStackWire> cSlots = new ArrayList<>(cLen);
            for (int i = 0; i < cLen; i++) cSlots.add(WireTypes.ItemStackWire.read(r));
            return new InventorySnapshot(botId, cid, title, pSlots, cSlots);
        }
    }

    public static final class ChatInbound implements Msg {
        public final String sender;
        public final String message;
        public final boolean isWhisper;
        public final WireTypes.Vec3d senderPos;
        public final String dimension;

        public ChatInbound(String sender, String message, boolean isWhisper, WireTypes.Vec3d senderPos, String dimension) {
            this.sender = sender;
            this.message = message;
            this.isWhisper = isWhisper;
            this.senderPos = senderPos;
            this.dimension = dimension;
        }

        @Override public int opcode() { return OP_CHAT_INBOUND; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(sender);
            w.writeString(message);
            w.writeBool(isWhisper);
            if (senderPos != null) {
                w.writeBool(true);
                senderPos.write(w);
            } else {
                w.writeBool(false);
            }
            w.writeString(dimension);
            return w.toByteArray();
        }

        public static ChatInbound decode(WireCodec.Reader r) throws IOException {
            String s = r.readString();
            String m = r.readString();
            boolean w = r.readBool();
            WireTypes.Vec3d p = r.readBool() ? WireTypes.Vec3d.read(r) : null;
            String d = r.readString();
            return new ChatInbound(s, m, w, p, d);
        }
    }

    public static final class ActionAck implements Msg {
        public final long actionId;
        public final boolean success;
        public final String reason;

        public ActionAck(long actionId, boolean success, String reason) {
            this.actionId = actionId;
            this.success = success;
            this.reason = reason;
        }

        @Override public int opcode() { return OP_ACTION_ACK; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeU64(actionId);
            w.writeBool(success);
            w.writeOptString(reason);
            return w.toByteArray();
        }
    }

    public static final class SetWaypointPath implements Msg {
        public final long pathId;
        public final String dimension;
        public final List<WireTypes.WaypointNode> nodes;

        public SetWaypointPath(long pathId, String dimension, List<WireTypes.WaypointNode> nodes) {
            this.pathId = pathId;
            this.dimension = dimension;
            this.nodes = nodes;
        }

        @Override public int opcode() { return OP_SET_WAYPOINT_PATH; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeU64(pathId);
            w.writeString(dimension);
            w.writeVarInt(nodes.size());
            for (WireTypes.WaypointNode n : nodes) n.write(w);
            return w.toByteArray();
        }

        public static SetWaypointPath decode(WireCodec.Reader r) throws IOException {
            long pid = r.readU64();
            String dim = r.readString();
            int len = Math.max(0, r.readVarInt());
            List<WireTypes.WaypointNode> nodes = new ArrayList<>(len);
            for (int i = 0; i < len; i++) nodes.add(WireTypes.WaypointNode.read(r));
            return new SetWaypointPath(pid, dim, nodes);
        }
    }

    public static final class MotorCommand implements Msg {
        public final long actionId;
        public final int kind;
        public final WireTypes.BlockPos pos;
        public final WireTypes.BlockFace face;
        public final String blockState;
        public final Long entityId;
        public final Integer hotbarSlot;
        public final float lookYaw;
        public final float lookPitch;

        public MotorCommand(
                long actionId,
                int kind,
                WireTypes.BlockPos pos,
                WireTypes.BlockFace face,
                String blockState,
                Long entityId,
                Integer hotbarSlot,
                float lookYaw,
                float lookPitch) {
            this.actionId = actionId;
            this.kind = kind;
            this.pos = pos;
            this.face = face;
            this.blockState = blockState;
            this.entityId = entityId;
            this.hotbarSlot = hotbarSlot;
            this.lookYaw = lookYaw;
            this.lookPitch = lookPitch;
        }

        @Override public int opcode() { return OP_MOTOR_COMMAND; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeU64(actionId);
            w.writeU8(kind);
            if (pos != null) { w.writeBool(true); pos.write(w); } else { w.writeBool(false); }
            if (face != null) { w.writeBool(true); w.writeU8(face.code); } else { w.writeBool(false); }
            w.writeOptString(blockState);
            if (entityId != null) { w.writeBool(true); w.writeU64(entityId.longValue()); } else { w.writeBool(false); }
            if (hotbarSlot != null) { w.writeBool(true); w.writeU8(hotbarSlot.intValue()); } else { w.writeBool(false); }
            w.writeF32(lookYaw);
            w.writeF32(lookPitch);
            return w.toByteArray();
        }

        public static MotorCommand decode(WireCodec.Reader r) throws IOException {
            long aid = r.readU64();
            int kind = r.readU8();
            WireTypes.BlockPos pos = r.readBool() ? WireTypes.BlockPos.read(r) : null;
            WireTypes.BlockFace face = r.readBool() ? WireTypes.BlockFace.fromCode(r.readU8()) : null;
            String state = r.readOptString();
            Long eid = r.readBool() ? Long.valueOf(r.readU64()) : null;
            Integer slot = r.readBool() ? Integer.valueOf(r.readU8()) : null;
            float yaw = r.readF32();
            float pitch = r.readF32();
            return new MotorCommand(aid, kind, pos, face, state, eid, slot, yaw, pitch);
        }
    }

    public static final class ContainerClickBatch implements Msg {
        public final long actionId;
        public final int containerId;
        public final List<WireTypes.ContainerClickOp> ops;

        public ContainerClickBatch(long actionId, int containerId, List<WireTypes.ContainerClickOp> ops) {
            this.actionId = actionId;
            this.containerId = containerId;
            this.ops = ops;
        }

        @Override public int opcode() { return OP_CONTAINER_CLICK_BATCH; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeU64(actionId);
            w.writeI32(containerId);
            w.writeVarInt(ops.size());
            for (WireTypes.ContainerClickOp op : ops) op.write(w);
            return w.toByteArray();
        }

        public static ContainerClickBatch decode(WireCodec.Reader r) throws IOException {
            long aid = r.readU64();
            int cid = r.readI32();
            int len = Math.max(0, r.readVarInt());
            List<WireTypes.ContainerClickOp> ops = new ArrayList<>(len);
            for (int i = 0; i < len; i++) ops.add(WireTypes.ContainerClickOp.read(r));
            return new ContainerClickBatch(aid, cid, ops);
        }
    }

    public static final class SendChatOut implements Msg {
        public final String message;

        public SendChatOut(String message) {
            this.message = message;
        }

        @Override public int opcode() { return OP_SEND_CHAT_OUT; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(message);
            return w.toByteArray();
        }

        public static SendChatOut decode(WireCodec.Reader r) throws IOException {
            return new SendChatOut(r.readString());
        }
    }

    public static final class HudOverlayUpdate implements Msg {
        public final List<WireTypes.BotHudSummary> botSummaries;
        public final List<WireTypes.BlockPos> activePath;
        public final List<WireTypes.HudZoneWire> zones;

        public HudOverlayUpdate(
                List<WireTypes.BotHudSummary> botSummaries,
                List<WireTypes.BlockPos> activePath,
                List<WireTypes.HudZoneWire> zones) {
            this.botSummaries = botSummaries;
            this.activePath = activePath;
            this.zones = zones;
        }

        @Override public int opcode() { return OP_HUD_OVERLAY_UPDATE; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeVarInt(botSummaries.size());
            for (WireTypes.BotHudSummary s : botSummaries) {
                w.writeString(s.name);
                s.pos.write(w);
                w.writeString(s.task);
            }
            w.writeVarInt(activePath.size());
            for (WireTypes.BlockPos p : activePath) p.write(w);
            return w.toByteArray();
        }

        public static HudOverlayUpdate decode(WireCodec.Reader r) throws IOException {
            int sumLen = Math.max(0, r.readVarInt());
            List<WireTypes.BotHudSummary> sums = new ArrayList<>(sumLen);
            for (int i = 0; i < sumLen; i++) {
                sums.add(new WireTypes.BotHudSummary(r.readString(), WireTypes.Vec3d.read(r), r.readString()));
            }
            int pathLen = Math.max(0, r.readVarInt());
            List<WireTypes.BlockPos> path = new ArrayList<>(pathLen);
            for (int i = 0; i < pathLen; i++) path.add(WireTypes.BlockPos.read(r));
            int zLen = Math.max(0, r.readVarInt());
            List<WireTypes.HudZoneWire> zones = new ArrayList<>(zLen);
            for (int i = 0; i < zLen; i++) zones.add(WireTypes.HudZoneWire.read(r));
            return new HudOverlayUpdate(sums, path, zones);
        }
    }

    public static final class UniversalCommand implements Msg {
        public final long actionId;
        public final String actionKind;
        public final String payloadJson;

        public UniversalCommand(long actionId, String actionKind, String payloadJson) {
            this.actionId = actionId;
            this.actionKind = actionKind;
            this.payloadJson = payloadJson == null ? "{}" : payloadJson;
        }

        @Override public int opcode() { return OP_UNIVERSAL_COMMAND; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeU64(actionId);
            w.writeString(actionKind);
            w.writeString(payloadJson);
            return w.toByteArray();
        }

        public static UniversalCommand decode(WireCodec.Reader r) throws IOException {
            return new UniversalCommand(r.readU64(), r.readString(), r.readString());
        }
    }

    public static final class UniversalState implements Msg {
        public final String botId;
        public final long actionId;
        public final String stateKind;
        public final String payloadJson;

        public UniversalState(String botId, long actionId, String stateKind, String payloadJson) {
            this.botId = botId;
            this.actionId = actionId;
            this.stateKind = stateKind;
            this.payloadJson = payloadJson == null ? "{}" : payloadJson;
        }

        @Override public int opcode() { return OP_UNIVERSAL_STATE; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(botId);
            w.writeU64(actionId);
            w.writeString(stateKind);
            w.writeString(payloadJson);
            return w.toByteArray();
        }

        public static UniversalState decode(WireCodec.Reader r) throws IOException {
            return new UniversalState(r.readString(), r.readU64(), r.readString(), r.readString());
        }
    }

    public static final class VideoFrame implements Msg {
        public final String botId;
        public final int width;
        public final int height;
        public final String mime;
        public final long timestampMs;
        public final byte[] frameBytes;

        public VideoFrame(String botId, int width, int height, String mime, long timestampMs, byte[] frameBytes) {
            this.botId = botId;
            this.width = width;
            this.height = height;
            this.mime = mime;
            this.timestampMs = timestampMs;
            this.frameBytes = frameBytes == null ? new byte[0] : frameBytes;
        }

        @Override public int opcode() { return OP_VIDEO_FRAME; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(botId);
            w.writeU16(width);
            w.writeU16(height);
            w.writeString(mime);
            w.writeU64(timestampMs);
            w.writeBytes(frameBytes);
            return w.toByteArray();
        }

        public static VideoFrame decode(WireCodec.Reader r) throws IOException {
            return new VideoFrame(r.readString(), r.readU16(), r.readU16(), r.readString(), r.readU64(), r.readBytes());
        }
    }

    public static final class BlockStateMap implements Msg {
        public final String mcVersion;
        public final List<WireTypes.BlockStateRangeWire> ranges;

        public BlockStateMap(String mcVersion, List<WireTypes.BlockStateRangeWire> ranges) {
            this.mcVersion = mcVersion == null ? "" : mcVersion;
            this.ranges = ranges == null ? java.util.Collections.emptyList() : ranges;
        }

        @Override public int opcode() { return OP_BLOCK_STATE_MAP; }

        @Override
        public byte[] encodePayload() throws IOException {
            WireCodec.Writer w = new WireCodec.Writer();
            w.writeString(mcVersion);
            w.writeVarInt(ranges.size());
            for (WireTypes.BlockStateRangeWire range : ranges) {
                range.write(w);
            }
            return w.toByteArray();
        }
    }

    public static Msg decodeFrame(byte[] fullFrameBytes) throws IOException {
        if (fullFrameBytes.length < 6) {
            throw new IOException("Frame too short");
        }
        WireCodec.Reader hdr = new WireCodec.Reader(fullFrameBytes);
        int len = hdr.readI32();
        int op = hdr.readU16();
        byte[] payload = new byte[Math.max(0, len - 2)];
        System.arraycopy(fullFrameBytes, 6, payload, 0, payload.length);
        return decodePayload(op, payload);
    }

    public static Msg decodePayload(int opcode, byte[] payload) throws IOException {
        WireCodec.Reader r = new WireCodec.Reader(payload);
        switch (opcode) {
            case OP_HELLO: return Hello.decode(r);
            case OP_WELCOME: return Welcome.decode(r);
            case OP_INVENTORY_SNAPSHOT: return InventorySnapshot.decode(r);
            case OP_CHAT_INBOUND: return ChatInbound.decode(r);
            case OP_SET_WAYPOINT_PATH: return SetWaypointPath.decode(r);
            case OP_MOTOR_COMMAND: return MotorCommand.decode(r);
            case OP_CONTAINER_CLICK_BATCH: return ContainerClickBatch.decode(r);
            case OP_SEND_CHAT_OUT: return SendChatOut.decode(r);
            case OP_HUD_OVERLAY_UPDATE: return HudOverlayUpdate.decode(r);
            case OP_UNIVERSAL_COMMAND: return UniversalCommand.decode(r);
            case OP_UNIVERSAL_STATE: return UniversalState.decode(r);
            case OP_VIDEO_FRAME: return VideoFrame.decode(r);
            default: return null;
        }
    }
}
