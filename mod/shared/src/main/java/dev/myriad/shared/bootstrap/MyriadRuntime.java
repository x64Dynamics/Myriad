package dev.myriad.shared.bootstrap;

import dev.myriad.shared.motor.EmergencyReflexes;
import dev.myriad.shared.motor.HumanKinematics;
import dev.myriad.shared.motor.PacedContainerDriver;
import dev.myriad.shared.motor.WaypointFollower;
import dev.myriad.shared.qol.HudOverlayModel;
import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import java.io.IOException;
import java.util.List;

public final class MyriadRuntime {
    private final MyriadConfig config;
    private final MyriadPlatforms.WorldPlatform world;
    private final MyriadPlatforms.BotBodyPlatform body;
    private final MyriadPlatforms.ContainerPlatform containers;
    private final MyriadPlatforms.ModpackIntrospector introspector;
    private final MyriadPlatforms.HeadlessClientPlatform headlessPlatform;
    private final MyriadPlatforms.HumanClientPlatform humanPlatform;

    private final BrainSocketClient client;
    private final WaypointFollower follower = new WaypointFollower();
    private final PacedContainerDriver containerDriver = new PacedContainerDriver();
    private final HudOverlayModel hudModel = new HudOverlayModel();
    private volatile WireTypes.KinematicsPolicy policy = WireTypes.KinematicsPolicy.defaults();
    private long tickCounter = 0L;

    public MyriadRuntime(
            MyriadConfig config,
            MyriadPlatforms.WorldPlatform world,
            MyriadPlatforms.BotBodyPlatform body,
            MyriadPlatforms.ContainerPlatform containers,
            MyriadPlatforms.ModpackIntrospector introspector,
            MyriadPlatforms.HeadlessClientPlatform headlessPlatform,
            MyriadPlatforms.HumanClientPlatform humanPlatform) {
        this.config = config;
        this.world = world;
        this.body = body;
        this.containers = containers;
        this.introspector = introspector;
        this.headlessPlatform = headlessPlatform;
        this.humanPlatform = humanPlatform;
        this.client = new BrainSocketClient(config.brainHost, config.brainPort);
    }

    public void start() throws IOException {
        if (config.headlessClient && headlessPlatform != null) {
            headlessPlatform.stripRenderingAndAudio();
        }
        WireMessage.Hello hello = new WireMessage.Hello(
                config.botId,
                config.botName,
                config.bodyKind,
                introspector.getMinecraftVersion(),
                introspector.getLoaderName(),
                config.rolePreset,
                config.capabilities);
        client.connect(hello);
    }

    public void onGameTick(long nowMs) {
        tickCounter++;
        // 1. Drain inbound Brain commands
        WireMessage.Msg msg;
        while ((msg = client.poll()) != null) {
            if (msg instanceof WireMessage.Welcome) {
                this.policy = ((WireMessage.Welcome) msg).kinematics;
            } else if (msg instanceof WireMessage.SetWaypointPath) {
                follower.setPath(((WireMessage.SetWaypointPath) msg).nodes);
            } else if (msg instanceof WireMessage.ContainerClickBatch) {
                WireMessage.ContainerClickBatch batch = (WireMessage.ContainerClickBatch) msg;
                containerDriver.enqueue(batch.containerId, batch.ops, nowMs, policy);
            } else if (msg instanceof WireMessage.SendChatOut) {
                body.sendChat(((WireMessage.SendChatOut) msg).message);
            } else if (msg instanceof WireMessage.HudOverlayUpdate) {
                hudModel.updateFrom((WireMessage.HudOverlayUpdate) msg);
            } else if (msg instanceof WireMessage.MotorCommand) {
                executeMotor((WireMessage.MotorCommand) msg);
            }
        }

        // 2. Zero-latency local survival reflexes
        List<WireTypes.ItemStackWire> slots = containers.snapshotPlayerSlots();
        if (!EmergencyReflexes.checkAndReact(body, world, slots)) {
            follower.tick(body, policy);
        }

        // 3. Paced container click driver (Mouse Tweaks / Chest Sort / Crafting)
        containerDriver.tick(containers, nowMs);

        // 4. Stream telemetry every 2 ticks
        if (client.isConnected() && tickCounter % 2 == 0) {
            try {
                client.send(new WireMessage.BotTelemetry(
                        body.getBotId(),
                        world.getDimensionId(),
                        body.getPosition(),
                        body.getVelocity(),
                        body.getYaw(),
                        body.getPitch(),
                        body.getHealth(),
                        body.getFoodLevel(),
                        body.getSelectedHotbarSlot(),
                        null));
            } catch (IOException ignored) {
            }
        }

        // 5. Optional Human-Client HUD overlay
        if (config.enableHumanHudAndQol && !config.headlessClient && humanPlatform != null) {
            humanPlatform.renderHudOverlay(hudModel);
        }
    }

    private void executeMotor(WireMessage.MotorCommand cmd) {
        switch (cmd.kind) {
            case 0: // Stop
                follower.clear();
                body.moveInput(0f, 0f, false, false, false);
                break;
            case 1: // DigBlock
                if (cmd.pos != null && cmd.face != null) {
                    smoothAim(cmd.lookYaw, cmd.lookPitch);
                    body.digBlock(cmd.pos, cmd.face);
                }
                break;
            case 2: // PlaceBlockState
                if (cmd.pos != null && cmd.face != null) {
                    smoothAim(cmd.lookYaw, cmd.lookPitch);
                    body.placeBlock(cmd.pos, cmd.face, cmd.blockState);
                }
                break;
            case 3: // InteractBlockFace
                if (cmd.pos != null && cmd.face != null) {
                    smoothAim(cmd.lookYaw, cmd.lookPitch);
                    body.interactFace(cmd.pos, cmd.face);
                }
                break;
            case 5: // EquipHotbar
                if (cmd.hotbarSlot != null) {
                    body.selectHotbarSlot(cmd.hotbarSlot.intValue());
                }
                break;
            case 8: // SmoothLookAt
                smoothAim(cmd.lookYaw, cmd.lookPitch);
                break;
            default:
                break;
        }
    }

    private void smoothAim(float yaw, float pitch) {
        float[] next = HumanKinematics.stepToward(body.getYaw(), body.getPitch(), yaw, pitch, policy);
        body.setLookAngles(next[0], next[1]);
    }

    public void onPlayerChatObserved(String sender, String text, WireTypes.Vec3d senderPos) throws IOException {
        if (client.isConnected()) {
            client.send(new WireMessage.ChatInbound(
                    sender, text, false, senderPos, world.getDimensionId()));
        }
    }

    public HudOverlayModel getHudModel() { return hudModel; }
    public BrainSocketClient getClient() { return client; }
    public WaypointFollower getFollower() { return follower; }
    public PacedContainerDriver getContainerDriver() { return containerDriver; }

    public void shutdown() throws IOException {
        client.close();
    }
}
