package dev.myriad;

import dev.myriad.qol.ChestSortPlanner;
import dev.myriad.wire.BrainSocketClient;
import dev.myriad.wire.MiniJson;
import dev.myriad.wire.WireMessage;
import dev.myriad.wire.WireTypes;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.rendering.v1.HudRenderCallback;
import net.fabricmc.fabric.api.client.screen.v1.ScreenEvents;
import net.fabricmc.fabric.api.client.screen.v1.Screens;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.network.chat.Component;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.phys.Vec3;

import java.io.IOException;
import java.util.Arrays;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;

/**
 * Pure Fabric 1.21.1 client entrypoint for Project Myriad.
 * Connects immediately (TitleScreen onwards) to the Rust Brain over TCP binary wire,
 * streams live compressed OpenGL VideoFrames, pushes full GUI/Settings/Session/LAN state,
 * injects interactive in-GUI [Myriad Sort] on containers, and dispatches full UniversalCommand KVM controls.
 */
public final class ClientSession {
    private static ClientSession instance;

    private final FrameStreamer frameStreamer = new FrameStreamer();
    private final ClientController controller = new ClientController(frameStreamer);
    private final HudRenderer hudRenderer = new HudRenderer();

    private BrainSocketClient client;
    private String botId;
    private String botName;
    private long ticks = 0L;
    private long lastReconnectAttemptMs = 0L;
    private boolean initializedOptions = false;

    public static void initializeClient() {
        new ClientSession().onInitializeClient();
    }

    public static ClientSession getInstance() {
        return instance;
    }

    public FrameStreamer getFrameStreamer() {
        return frameStreamer;
    }

    public void onPostRenderFrame(Minecraft mc) {
        if (client != null && client.isConnected()) {
            frameStreamer.captureOnRenderFrame(mc, client, botId);
        }
    }

    public void onInitializeClient() {
        instance = this;
        HudRenderCallback.EVENT.register(hudRenderer::render);
        ClientTickEvents.END_CLIENT_TICK.register(this::onClientTick);
        ScreenEvents.AFTER_INIT.register((mc, screen, scaledWidth, scaledHeight) -> {
            if (screen instanceof AbstractContainerScreen<?>) {
                final AbstractContainerScreen<?> acs = (AbstractContainerScreen<?>) screen;
                final AbstractContainerMenu menu = acs.getMenu();
                if (menu.slots.size() > 45) {
                    int bx = (scaledWidth + 176) / 2 - 74;
                    int by = Math.max(4, (scaledHeight - 166) / 2 - 18);
                    Screens.getButtons(screen).add(
                            Button.builder(Component.literal("Myriad Sort"), btn -> sortOpenContainer(mc, menu))
                                    .bounds(bx, by, 72, 16)
                                    .build());
                }
            }
        });
    }

    private static void sortOpenContainer(Minecraft mc, AbstractContainerMenu menu) {
        if (mc.gameMode == null || mc.player == null) return;
        int containerSlots = Math.max(0, menu.slots.size() - 36);
        List<WireTypes.ItemStackWire> items = new ArrayList<>();
        for (int i = 0; i < containerSlots; i++) {
            Slot s = menu.slots.get(i);
            if (!s.getItem().isEmpty()) {
                items.add(ItemComponents.toWireStack((short) i, s.getItem()));
            }
        }
        List<WireTypes.ItemStackWire> sorted =
                ChestSortPlanner.mergeAndSort(items, ChestSortPlanner.SortMode.BY_CATEGORY);
        List<WireTypes.ContainerClickOp> ops =
                ChestSortPlanner.buildSortOps(sorted, WireTypes.KinematicsPolicy.defaults());
        for (WireTypes.ContainerClickOp op : ops) {
            if (op.slot >= 0 && op.slot < containerSlots) {
                ClickType ct = (op.clickMode >= 0 && op.clickMode < ClickType.values().length)
                        ? ClickType.values()[op.clickMode]
                        : ClickType.PICKUP;
                mc.gameMode.handleInventoryMouseClick(menu.containerId, op.slot, op.button, ct, mc.player);
            }
        }
    }

    private void onClientTick(Minecraft mc) {
        ticks++;
        if (!initializedOptions && mc.options != null) {
            initializedOptions = true;
            if (Boolean.parseBoolean(System.getProperty("myriad.autoStream", "true"))) {
                mc.options.pauseOnLostFocus = false;
            }
            String devAddr = System.getProperty("myriad.devServerAddr", "").trim();
            if (!devAddr.isEmpty()) {
                try {
                    net.minecraft.client.multiplayer.ServerList list =
                            new net.minecraft.client.multiplayer.ServerList(mc);
                    list.load();
                    if (list.get(devAddr) == null) {
                        list.add(new net.minecraft.client.multiplayer.ServerData(
                                "Myriad Local Dev Server",
                                devAddr,
                                net.minecraft.client.multiplayer.ServerData.Type.OTHER), false);
                        list.save();
                    }
                } catch (Throwable ignored) {
                }
            }
            String autoAddr = System.getProperty("myriad.autoConnectAddr", "").trim();
            if (!autoAddr.isEmpty()) {
                controller.queueConnectWhenReady(autoAddr, "Myriad Local Dev Server");
            }
        }

        if (botName == null) {
            botName = System.getProperty("myriad.clientBotName",
                    mc.getUser() != null ? mc.getUser().getName() : "ClientBot");
            botId = "client-" + botName.toLowerCase(Locale.ROOT);
        }

        ensureConnected();
        controller.tick(mc);
        hudRenderer.setStatus(client != null && client.isConnected(), frameStreamer.isEnabled());

        if (client != null && client.isConnected()) {
            drainWireCommands(mc);

            if (ticks % 10 == 0) {
                sendTelemetry(mc);
                sendUniversalState(0L, "gui", MiniJson.stringify(controller.buildGuiState(mc)));
                sendUniversalState(0L, "session", MiniJson.stringify(controller.buildSessionMap(mc)));
            }
            if (ticks % 40 == 0) {
                sendUniversalState(0L, "settings", MiniJson.stringify(controller.buildSettingsMap(mc)));
                if (mc.player != null) {
                    sendClientInventorySnapshot(mc);
                }
            }
        }
    }

    private void ensureConnected() {
        if (client != null && client.isConnected()) {
            return;
        }
        long now = System.currentTimeMillis();
        if (now - lastReconnectAttemptMs < 3000L) {
            return;
        }
        lastReconnectAttemptMs = now;

        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        try {
            BrainSocketClient next = new BrainSocketClient(host, port);
            WireTypes.BodyKind clientKind = Boolean.getBoolean("myriad.clientAutonomous")
                    ? WireTypes.BodyKind.HEADLESS_MODDED_CLIENT
                    : WireTypes.BodyKind.HUMAN_CLIENT;
            next.connect(new WireMessage.Hello(
                    botId,
                    botName,
                    clientKind,
                    "1.21.1",
                    "fabric",
                    "all_in_one",
                    Arrays.asList("universal", "kvm", "video_stream", "worlds", "lan", "settings", "entity_camera")));
            this.client = next;
            VersionAdapter.LOGGER.info("Client {} ({}) connected to Brain {}:{}", botName, clientKind, host, port);
        } catch (IOException e) {
            VersionAdapter.LOGGER.warn("Client {} could not reach Brain {}:{} ({})", botName, host, port, e.getMessage());
        }
    }

    private void drainWireCommands(Minecraft mc) {
        WireMessage.Msg msg;
        while ((msg = client.poll()) != null) {
            if (msg instanceof WireMessage.HudOverlayUpdate) {
                hudRenderer.getModel().updateFrom((WireMessage.HudOverlayUpdate) msg);
            } else if (msg instanceof WireMessage.UniversalCommand) {
                WireMessage.UniversalCommand cmd = (WireMessage.UniversalCommand) msg;
                ClientController.DispatchOutcome res = controller.execute(mc, cmd.actionKind, cmd.payloadJson);
                sendUniversalState(cmd.actionId, res.stateKind, MiniJson.stringify(res.payload));
            } else if (msg instanceof WireMessage.SendChatOut && mc.gui != null) {
                // Never echo back via mc.getConnection().sendChat(), which triggers an infinite ServerMessageEvents loop
                String text = ((WireMessage.SendChatOut) msg).message;
                if (mc.getSingleplayerServer() == null && !text.isEmpty()) {
                    mc.gui.getChat().addMessage(Component.literal(text));
                }
            }
        }
    }

    private void sendUniversalState(long actionId, String stateKind, String json) {
        if (client == null || !client.isConnected()) return;
        try {
            client.send(new WireMessage.UniversalState(botId, actionId, stateKind, json));
        } catch (IOException ignored) {
        }
    }

    private void sendTelemetry(Minecraft mc) {
        if (client == null || !client.isConnected()) return;
        try {
            if (mc.player != null && mc.level != null) {
                Vec3 v = mc.player.getDeltaMovement();
                client.send(new WireMessage.BotTelemetry(
                        botId,
                        mc.level.dimension().location().toString(),
                        new WireTypes.Vec3d(mc.player.getX(), mc.player.getY(), mc.player.getZ()),
                        new WireTypes.Vec3d(v.x, v.y, v.z),
                        mc.player.getYRot(),
                        mc.player.getXRot(),
                        mc.player.getHealth(),
                        mc.player.getFoodData().getFoodLevel(),
                        mc.player.getInventory().selected,
                        mc.screen != null ? ("Screen:" + mc.screen.getClass().getSimpleName()) : null));
            } else {
                String screenLabel = mc.screen != null ? ("Menu:" + mc.screen.getClass().getSimpleName()) : "TitleScreen";
                client.send(new WireMessage.BotTelemetry(
                        botId,
                        "minecraft:menu",
                        new WireTypes.Vec3d(0.0, 64.0, 0.0),
                        new WireTypes.Vec3d(0.0, 0.0, 0.0),
                        0f, 0f, 20f, 20, 0, screenLabel));
            }
        } catch (IOException ignored) {
        }
    }

    private void sendClientInventorySnapshot(Minecraft mc) {
        if (client == null || !client.isConnected() || mc.player == null) return;
        List<WireTypes.ItemStackWire> slots = new ArrayList<>();
        for (int i = 0; i < mc.player.getInventory().getContainerSize(); i++) {
            ItemStack st = mc.player.getInventory().getItem(i);
            if (!st.isEmpty()) {
                slots.add(ItemComponents.toWireStack((short) i, st));
            }
        }
        try {
            client.send(new WireMessage.InventorySnapshot(
                    botId, mc.player.containerMenu.containerId, null, slots, Collections.emptyList()));
        } catch (IOException ignored) {
        }
    }
}
