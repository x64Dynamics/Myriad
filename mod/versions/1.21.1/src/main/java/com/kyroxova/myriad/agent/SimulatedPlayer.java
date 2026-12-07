package com.kyroxova.myriad.agent;

import com.mojang.authlib.GameProfile;
import com.kyroxova.myriad.ItemComponents;
import com.kyroxova.myriad.VersionAdapter;
import com.kyroxova.myriad.motor.WaypointFollower;
import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.BrainSocketClient;
import com.kyroxova.myriad.wire.MiniJson;
import com.kyroxova.myriad.wire.WireMessage;
import com.kyroxova.myriad.wire.WireTypes;
import io.netty.channel.embedded.EmbeddedChannel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.Connection;
import net.minecraft.network.DisconnectionDetails;
import net.minecraft.network.PacketListener;
import net.minecraft.network.PacketSendListener;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.common.ClientboundKeepAlivePacket;
import net.minecraft.network.protocol.common.ServerboundKeepAlivePacket;
import net.minecraft.network.protocol.game.ClientboundRotateHeadPacket;
import net.minecraft.network.protocol.game.ClientboundTeleportEntityPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.CommonListenerCookie;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.MoverType;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.GameType;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

/**
 * In-engine ServerPlayer fallback used only when a world has no reachable TCP socket
 * (e.g. closed singleplayer). Spawns with an honest empty survival inventory.
 */
public final class SimulatedPlayer extends ServerPlayer implements Platforms.BotBodyPlatform {
    public static final class DummyClientConnection extends Connection {
        private PacketListener storedListener;
        private boolean open = true;

        public DummyClientConnection() {
            super(PacketFlow.SERVERBOUND);
            new EmbeddedChannel(this);
        }

        @Override public <T extends PacketListener> void setupInboundProtocol(ProtocolInfo<T> info, T listener) { this.storedListener = listener; }
        @Override public void setupOutboundProtocol(ProtocolInfo<?> info) {}
        @Override public PacketListener getPacketListener() { return storedListener; }
        @Override public boolean isConnected() { return open; }
        @Override public boolean isMemoryConnection() { return false; }
        @Override public SocketAddress getRemoteAddress() { return new InetSocketAddress("127.0.0.1", 0); }
        @Override public void send(Packet<?> packet) { send(packet, null, true); }
        @Override public void send(Packet<?> packet, PacketSendListener listener) { send(packet, listener, true); }
        @Override public void send(Packet<?> packet, PacketSendListener listener, boolean flush) {
            if (packet instanceof ClientboundKeepAlivePacket && storedListener instanceof ServerCommonPacketListenerImpl) {
                long id = ((ClientboundKeepAlivePacket) packet).getId();
                ((ServerCommonPacketListenerImpl) storedListener).handleKeepAlive(new ServerboundKeepAlivePacket(id));
            }
            if (listener != null) listener.onSuccess();
        }
        @Override public void disconnect(DisconnectionDetails details) { open = false; }
        @Override public void handleDisconnection() { open = false; }
    }

    private final String botId;
    private final String botName;
    private final String rolePreset;
    private final WaypointFollower follower = new WaypointFollower();
    private final BrainSocketClient wireClient;
    private final AgentFlightOps flightOps = new AgentFlightOps();
    private WireTypes.KinematicsPolicy policy = WireTypes.KinematicsPolicy.defaults();

    private String activeTask = null;
    private long tickCounter = 0L;
    private int lastChunkX = Integer.MIN_VALUE;
    private int lastChunkZ = Integer.MIN_VALUE;
    private double lastStreamX = Double.NaN;
    private double lastStreamZ = Double.NaN;
    private double velY = 0.0;
    private int jumpCooldownTicks = 0;
    private int sneakUntilTick = 0;
    private float lastBroadcastYaw = 0f;
    private double lastBroadcastX = Double.NaN;
    private double lastBroadcastZ = Double.NaN;
    private volatile boolean pendingDespawn = false;
    private long lastStallReportMs = 0L;

    private SimulatedPlayer(MinecraftServer server, ServerLevel level, GameProfile profile,
                            String botId, String botName, String rolePreset, String host, int port) {
        super(server, level, profile, ClientInformation.createDefault());
        this.botId = botId;
        this.botName = botName;
        this.rolePreset = rolePreset;
        this.wireClient = new BrainSocketClient(host, port);
    }

    public static SimulatedPlayer spawn(MinecraftServer server, ServerLevel level, String botName,
                                        String rolePreset, double x, double y, double z, float yaw,
                                        String brainHost, int brainPort) {
        String botId = "sim-" + botName.toLowerCase(Locale.ROOT);
        UUID uuid = UUID.nameUUIDFromBytes(("OfflinePlayer:" + botName).getBytes(StandardCharsets.UTF_8));
        GameProfile profile = new GameProfile(uuid, botName);
        DummyClientConnection conn = new DummyClientConnection();
        SimulatedPlayer bot = new SimulatedPlayer(server, level, profile, botId, botName, rolePreset, brainHost, brainPort);

        server.getPlayerList().placeNewPlayer(conn, bot, CommonListenerCookie.createInitial(profile, false));
        Vec3 safePos = AgentFlightOps.findSafeSpawnPos(level, x, y, z, botName);
        bot.teleportTo(level, safePos.x, safePos.y, safePos.z, yaw, 0f);
        bot.setYHeadRot(yaw);
        bot.gameMode.changeGameModeForPlayer(GameType.SURVIVAL);

        bot.connectToBrain();
        AgentActions.streamNearbyChunks(bot, bot.wireClient, 2);
        bot.syncInventoryNow();
        bot.sendUniversalState(0L, "session", bot.buildSessionMap());
        bot.sendTelemetry();
        return bot;
    }

    void setVelY(double vy) { this.velY = vy; }

    private void connectToBrain() {
        try {
            wireClient.connect(new WireMessage.Hello(
                    botId, botName, WireTypes.BodyKind.SERVER_FAKE_PLAYER, "1.21.1", "fabric", rolePreset,
                    Arrays.asList("recipes", "containers", "shulkers", "universal")));
        } catch (IOException e) {
            VersionAdapter.LOGGER.warn("Agent {} could not connect to Brain: {}", botName, e.getMessage());
        }
    }

    public boolean tickBot() {
        if (pendingDespawn) return false;
        tickCounter++;
        if (jumpCooldownTicks > 0) jumpCooldownTicks--;
        flightOps.tickTimers();
        super.doTick();

        if (sneakUntilTick > 0 && tickCounter >= sneakUntilTick) {
            setShiftKeyDown(false);
            sneakUntilTick = 0;
        }
        if (tickCounter % 40 == 0 && (getFoodData().getFoodLevel() < 16 || getHealth() < 15.0f)) {
            AgentActions.eatBestFoodIfNeeded(this);
        }
        for (ItemEntity itemEnt : serverLevel().getEntitiesOfClass(ItemEntity.class, getBoundingBox().inflate(2.2))) {
            if (!itemEnt.isRemoved() && !itemEnt.hasPickUpDelay()) itemEnt.playerTouch(this);
        }

        drainBrainMessages();

        if (follower.remainingWaypoints() > 0) {
            follower.tick(this, policy);
        } else {
            if (isFallFlying() && onGround()) {
                stopFallFlying();
                flightOps.restoreChestArmorAfterFlight(this);
            } else if (flightOps.hasStashedArmor() && onGround()) {
                flightOps.restoreChestArmorAfterFlight(this);
            }
            if (activeTask != null && activeTask.startsWith("Navigating")) activeTask = null;
            moveInput(0f, 0f, false, false, tickCounter < sneakUntilTick);
        }

        if ((Double.isNaN(lastBroadcastX) || Math.abs(getX() - lastBroadcastX) > 0.08
                || Math.abs(getZ() - lastBroadcastZ) > 0.08 || Math.abs(getYRot() - lastBroadcastYaw) > 2.5f)
                && tickCounter % 2 == 0) {
            lastBroadcastX = getX();
            lastBroadcastZ = getZ();
            lastBroadcastYaw = getYRot();
            broadcastEntityTransform();
        }

        int cx = Math.floorDiv((int) Math.floor(getX()), 16);
        int cz = Math.floorDiv((int) Math.floor(getZ()), 16);
        if (cx != lastChunkX || cz != lastChunkZ || Double.isNaN(lastStreamX)
                || Math.hypot(getX() - lastStreamX, getZ() - lastStreamZ) >= 12.0) {
            lastChunkX = cx; lastChunkZ = cz; lastStreamX = getX(); lastStreamZ = getZ();
            AgentActions.streamNearbyChunks(this, wireClient, 2);
        }
        if (tickCounter % 5 == 0) sendTelemetry();
        if (tickCounter % 20 == 0) {
            syncInventoryNow();
            sendUniversalState(0L, "session", buildSessionMap());
        }
        return !pendingDespawn;
    }

    public void broadcastEntityTransform() {
        try {
            serverLevel().getChunkSource().broadcast(this, new ClientboundTeleportEntityPacket(this));
            byte headRot = (byte) Math.floor(getYHeadRot() * 256.0f / 360.0f);
            serverLevel().getChunkSource().broadcast(this, new ClientboundRotateHeadPacket(this, headRot));
        } catch (Throwable ignored) {}
    }

    private void drainBrainMessages() {
        if (!wireClient.isConnected()) return;
        WireMessage.Msg msg;
        while ((msg = wireClient.poll()) != null) {
            if (msg instanceof WireMessage.Welcome) {
                policy = ((WireMessage.Welcome) msg).kinematics;
            } else if (msg instanceof WireMessage.SendChatOut) {
                sendChat(((WireMessage.SendChatOut) msg).message);
            } else if (msg instanceof WireMessage.SetWaypointPath) {
                List<WireTypes.WaypointNode> nodes = ((WireMessage.SetWaypointPath) msg).nodes;
                follower.setPath(nodes);
                activeTask = nodes.isEmpty() ? null : ("Navigating (" + nodes.size() + " nodes)");
            } else if (msg instanceof WireMessage.MotorCommand) {
                handleMotorCommand((WireMessage.MotorCommand) msg);
            } else if (msg instanceof WireMessage.ContainerClickBatch) {
                WireMessage.ContainerClickBatch batch = (WireMessage.ContainerClickBatch) msg;
                ClickType[] all = ClickType.values();
                for (WireTypes.ContainerClickOp op : batch.ops) {
                    ClickType ct = (op.clickMode >= 0 && op.clickMode < all.length) ? all[op.clickMode] : ClickType.PICKUP;
                    containerMenu.clicked(op.slot, op.button, ct, this);
                }
                sendAck(batch.actionId, true, null);
                syncInventoryNow();
            } else if (msg instanceof WireMessage.UniversalCommand) {
                handleUniversalCommand((WireMessage.UniversalCommand) msg);
            }
        }
    }

    private void handleMotorCommand(WireMessage.MotorCommand cmd) {
        boolean ok = true;
        String err = null;
        switch (cmd.kind) {
            case 0: follower.clear(); activeTask = null; break;
            case 1: if (cmd.pos != null) ok = digBlock(cmd.pos, cmd.face); break;
            case 2: if (cmd.pos != null) ok = placeBlock(cmd.pos, cmd.face, cmd.blockState); break;
            case 3: if (cmd.pos != null) ok = interactFace(cmd.pos, cmd.face); break;
            case 4: ok = gameMode.useItem(this, serverLevel(), getMainHandItem(), InteractionHand.MAIN_HAND).consumesAction(); break;
            case 5: if (cmd.hotbarSlot != null) selectHotbarSlot(cmd.hotbarSlot); break;
            case 6: drop(true); break;
            case 7:
                Entity target = cmd.entityId != null ? serverLevel().getEntity(cmd.entityId.intValue()) : null;
                if (target != null) attack(target); else { ok = false; err = "Entity not found"; }
                break;
            case 8: setLookAngles(cmd.lookYaw, cmd.lookPitch); break;
            default: break;
        }
        sendAck(cmd.actionId, ok, err);
    }

    private void handleUniversalCommand(WireMessage.UniversalCommand cmd) {
        Map<String, Object> payload = MiniJson.parseObject(cmd.payloadJson);
        String kind = cmd.actionKind;
        Map<String, Object> res = new LinkedHashMap<>();
        String stateKind = "action_result";
        try {
            if ("bot.gather_nearest".equals(kind)) res = AgentActions.gatherNearest(this, payload);
            else if ("bot.craft".equals(kind)) res = AgentActions.proceduralCraft(this, server, payload);
            else if ("bot.drop_to_player".equals(kind)) res = AgentActions.dropToPlayer(this, payload);
            else if ("bot.attack_nearest_hostile".equals(kind)) res = AgentActions.attackNearestHostile(this, payload);
            else if ("bot.look_at".equals(kind)) res = handleLookAtTarget(payload);
            else if ("bot.eat".equals(kind)) {
                res.put("ok", AgentActions.eatBestFoodIfNeeded(this));
                res.put("food", getFoodData().getFoodLevel());
                res.put("health", getHealth());
            } else if ("gui.inspect".equals(kind)) { stateKind = "gui"; res = AgentActions.buildGuiSnapshot(this); }
            else if ("session.state".equals(kind)) { stateKind = "session"; res = buildSessionMap(); }
            else if ("session.disconnect".equals(kind)) { pendingDespawn = true; res.put("ok", true); }
            else if ("input.chat".equals(kind)) { sendChat("<" + botName + "> " + MiniJson.getString(payload, "message", "")); res.put("ok", true); }
            else { res.put("ok", false); res.put("error", "Unsupported action: " + kind); }
        } catch (Exception e) {
            res.put("ok", false); res.put("error", e.getMessage());
        }
        sendUniversalState(cmd.actionId, stateKind, res);
    }

    private Map<String, Object> handleLookAtTarget(Map<String, Object> payload) {
        String playerName = MiniJson.getString(payload, "player", "");
        boolean wave = MiniJson.getBoolean(payload, "greet", false);
        ServerPlayer sp = findOnlineHumanPlayer(playerName);
        double tx = (sp != null && !payload.containsKey("x")) ? sp.getX() : MiniJson.getDouble(payload, "x", getX());
        double ty = (sp != null && !payload.containsKey("x")) ? sp.getEyeY() : MiniJson.getDouble(payload, "y", getEyeY());
        double tz = (sp != null && !payload.containsKey("x")) ? sp.getZ() : MiniJson.getDouble(payload, "z", getZ());
        lookAtPoint(tx, ty, tz);
        if (wave) { setShiftKeyDown(true); sneakUntilTick = (int) (tickCounter + 6); swing(InteractionHand.MAIN_HAND, true); }
        broadcastEntityTransform();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true); out.put("yaw", getYRot()); out.put("pitch", getXRot());
        return out;
    }

    public ServerPlayer findOnlineHumanPlayer(String preferredName) {
        for (ServerPlayer sp : server.getPlayerList().getPlayers()) {
            if (sp instanceof SimulatedPlayer) continue;
            if (preferredName == null || preferredName.isEmpty() || sp.getName().getString().equalsIgnoreCase(preferredName)) return sp;
        }
        for (ServerPlayer sp : server.getPlayerList().getPlayers()) {
            if (!(sp instanceof SimulatedPlayer)) return sp;
        }
        return null;
    }

    public void lookAtPoint(double tx, double ty, double tz) {
        double dx = tx - getX(), dy = ty - getEyeY(), dz = tz - getZ();
        double horiz = Math.sqrt(dx * dx + dz * dz);
        setLookAngles((float) (Math.toDegrees(Math.atan2(dz, dx)) - 90.0), (float) (-Math.toDegrees(Math.atan2(dy, Math.max(1e-4, horiz)))));
    }

    private Map<String, Object> buildSessionMap() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("in_world", true);
        out.put("dimension", serverLevel().dimension().location().toString());
        out.put("game_mode", gameMode.getGameModeForPlayer().getName());
        return out;
    }

    private void sendUniversalState(long actionId, String stateKind, Map<String, Object> map) {
        if (!wireClient.isConnected()) return;
        try { wireClient.send(new WireMessage.UniversalState(botId, actionId, stateKind, MiniJson.stringify(map))); }
        catch (IOException ignored) {}
    }

    private void sendAck(long actionId, boolean success, String reason) {
        if (!wireClient.isConnected()) return;
        try { wireClient.send(new WireMessage.ActionAck(actionId, success, reason)); }
        catch (IOException ignored) {}
    }

    private void sendTelemetry() {
        if (!wireClient.isConnected()) return;
        Vec3 v = getDeltaMovement();
        try {
            wireClient.send(new WireMessage.BotTelemetry(
                    botId, serverLevel().dimension().location().toString(),
                    new WireTypes.Vec3d(getX(), getY(), getZ()), new WireTypes.Vec3d(v.x, v.y, v.z),
                    getYRot(), getXRot(), getHealth(), getFoodData().getFoodLevel(), getInventory().selected, activeTask));
        } catch (IOException ignored) {}
    }

    public void syncInventoryNow() {
        if (!wireClient.isConnected()) return;
        List<WireTypes.ItemStackWire> playerSlots = new ArrayList<>();
        for (int i = 0; i < getInventory().getContainerSize(); i++) {
            ItemStack stack = getInventory().getItem(i);
            if (!stack.isEmpty()) playerSlots.add(ItemComponents.toWireStack((short) i, stack));
        }
        try {
            wireClient.send(new WireMessage.InventorySnapshot(botId, containerMenu.containerId, null, playerSlots, java.util.Collections.emptyList()));
        } catch (IOException ignored) {}
    }

    public void cleanupDespawn() {
        try { wireClient.close(); } catch (IOException ignored) {}
        server.getPlayerList().remove(this);
    }

    public void forwardChatToBrain(ServerPlayer sender, String text) {
        if (!wireClient.isConnected()) return;
        try {
            wireClient.send(new WireMessage.ChatInbound(sender.getName().getString(), text, false,
                    new WireTypes.Vec3d(sender.getX(), sender.getY(), sender.getZ()),
                    sender.serverLevel().dimension().location().toString()));
        } catch (IOException ignored) {}
    }

    @Override public String getBotId() { return botId; }
    @Override public String getBotName() { return botName; }
    @Override public WireTypes.Vec3d getPosition() { return new WireTypes.Vec3d(getX(), getY(), getZ()); }
    @Override public WireTypes.Vec3d getVelocity() { Vec3 v = getDeltaMovement(); return new WireTypes.Vec3d(v.x, v.y, v.z); }
    @Override public float getYaw() { return getYRot(); }
    @Override public float getPitch() { return getXRot(); }
    @Override public int getFoodLevel() { return getFoodData().getFoodLevel(); }
    @Override public int getSelectedHotbarSlot() { return getInventory().selected; }
    @Override public void setLookAngles(float yaw, float pitch) { setYRot(yaw); setYHeadRot(yaw); setXRot(Math.max(-90f, Math.min(90f, pitch))); }
    @Override public void selectHotbarSlot(int slot) { getInventory().selected = Math.max(0, Math.min(8, slot)); }
    @Override public boolean isFallFlying() { return super.isFallFlying(); }
    @Override public boolean startElytraFlight(boolean boostWithRocket) { return flightOps.startElytraFlight(this, boostWithRocket); }
    @Override public void elytraSteer(float yaw, float pitch, boolean boostRocket) { flightOps.elytraSteer(this, yaw, pitch, boostRocket); }

    @Override
    public void moveInput(float forward, float strafe, boolean jump, boolean sprint, boolean sneak) {
        double rad = Math.toRadians(getYRot());
        double fwdX = -Math.sin(rad), fwdZ = Math.cos(rad);
        double speed = sneak ? 0.095 : (sprint ? 0.28 : 0.215);
        double dx = (fwdX * forward - fwdZ * strafe) * speed;
        double dz = (fwdZ * forward + fwdX * strafe) * speed;
        boolean triggerJump = jump;
        ServerLevel lvl = serverLevel();
        if (forward > 0.2f && onGround() && jumpCooldownTicks == 0) {
            BlockPos ahead = BlockPos.containing(getX() + fwdX * 0.75, getY() + 0.1, getZ() + fwdZ * 0.75);
            if (!lvl.getBlockState(ahead).getCollisionShape(lvl, ahead).isEmpty()
                    && lvl.getBlockState(ahead.above()).getCollisionShape(lvl, ahead.above()).isEmpty()
                    && lvl.getBlockState(ahead.above(2)).getCollisionShape(lvl, ahead.above(2)).isEmpty()) {
                triggerJump = true;
            }
        }
        if (isInWater()) velY = triggerJump ? 0.14 : Math.max(-0.04, velY * 0.8 + 0.015);
        else if (onGround()) { velY = (triggerJump && jumpCooldownTicks == 0) ? 0.42 : -0.04; if (triggerJump && jumpCooldownTicks == 0) jumpCooldownTicks = 6; }
        else velY = Math.max(-3.0, (velY - 0.08) * 0.98);
        setSprinting(sprint && forward > 0.2f && !sneak);
        setShiftKeyDown(sneak);
        setDeltaMovement(dx, velY, dz);
        hasImpulse = true;
        move(MoverType.SELF, new Vec3(dx, velY, dz));
        if ((onGround() && velY < 0.0) || (verticalCollision && velY > 0.0)) velY = 0.0;
        lvl.getChunkSource().move(this);
    }

    @Override
    public boolean digBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face) {
        BlockPos bp = new BlockPos(pos.x, pos.y, pos.z);
        if (distanceToSqr(bp.getX() + 0.5, bp.getY() + 0.5, bp.getZ() + 0.5) > 25.0) return false;
        lookAtPoint(bp.getX() + 0.5, bp.getY() + 0.5, bp.getZ() + 0.5);
        swing(InteractionHand.MAIN_HAND, true);
        boolean ok = gameMode.destroyBlock(bp);
        if (ok) syncInventoryNow();
        return ok;
    }

    @Override
    public boolean placeBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face, String expectedState) {
        if (expectedState != null) {
            ResourceLocation rl = ResourceLocation.tryParse(expectedState);
            if (rl != null) {
                Item wanted = BuiltInRegistries.ITEM.get(rl);
                for (int i = 0; i < 9; i++) {
                    if (getInventory().getItem(i).is(wanted)) { getInventory().selected = i; break; }
                }
            }
        }
        return interactFace(pos, face);
    }

    @Override
    public boolean interactFace(WireTypes.BlockPos pos, WireTypes.BlockFace face) {
        BlockPos bp = new BlockPos(pos.x, pos.y, pos.z);
        lookAtPoint(bp.getX() + 0.5, bp.getY() + 0.5, bp.getZ() + 0.5);
        swing(InteractionHand.MAIN_HAND, true);
        Direction dir = AgentActions.toDirection(face);
        BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(bp), dir, bp, false);
        InteractionResult r = gameMode.useItemOn(this, serverLevel(), getMainHandItem(), InteractionHand.MAIN_HAND, hit);
        return r.consumesAction();
    }

    @Override public void sendChat(String message) { server.getPlayerList().broadcastSystemMessage(Component.literal(VersionAdapter.formatBotChatLine(message)), false); }

    @Override
    public void reportNavigationStall(WireTypes.BlockPos stuckAt, WireTypes.BlockPos target, String reason) {
        long now = System.currentTimeMillis();
        if (now - lastStallReportMs < 2500L) return;
        lastStallReportMs = now;
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("stuck_x", stuckAt.x); map.put("stuck_y", stuckAt.y); map.put("stuck_z", stuckAt.z);
        map.put("target_x", target.x); map.put("target_y", target.y); map.put("target_z", target.z);
        map.put("reason", reason); map.put("dimension", serverLevel().dimension().location().toString());
        sendUniversalState(0L, "nav_feedback", map);
    }
}
