package com.kyroxova.myriad;

import com.kyroxova.myriad.wire.BrainSocketClient;
import com.kyroxova.myriad.wire.WireMessage;
import com.kyroxova.myriad.wire.WireTypes;
import cpw.mods.fml.common.eventhandler.SubscribeEvent;
import cpw.mods.fml.common.gameevent.TickEvent;
import net.minecraft.client.Minecraft;

import java.io.IOException;
import java.util.Collections;

/**
 * Forge 1.7.10 client-side human observation session bridge to Central Brain.
 */
public final class ClientSession1710 {
    private static final ClientSession1710 INSTANCE = new ClientSession1710();
    private BrainSocketClient clientSocket = null;
    private long ticks = 0L;

    private ClientSession1710() {}

    public static ClientSession1710 instance() {
        return INSTANCE;
    }

    @SubscribeEvent
    public void onClientTick(TickEvent.ClientTickEvent event) {
        if (event.phase != TickEvent.Phase.END) return;
        Minecraft mc = Minecraft.getMinecraft();
        if (mc == null || mc.theWorld == null || mc.thePlayer == null) {
            if (clientSocket != null) {
                try { clientSocket.close(); } catch (IOException ignored) {}
                clientSocket = null;
            }
            return;
        }
        ticks++;
        if (clientSocket == null && ticks % 40L == 0L) {
            connectClient(mc);
        }
        if (clientSocket != null && clientSocket.isConnected() && ticks % 10L == 0L) {
            try {
                clientSocket.send(new WireMessage.BotTelemetry(
                        "client-" + mc.thePlayer.getCommandSenderName().toLowerCase(),
                        "minecraft:overworld",
                        new WireTypes.Vec3d(mc.thePlayer.posX, mc.thePlayer.posY, mc.thePlayer.posZ),
                        new WireTypes.Vec3d(mc.thePlayer.motionX, mc.thePlayer.motionY, mc.thePlayer.motionZ),
                        mc.thePlayer.rotationYaw,
                        mc.thePlayer.rotationPitch,
                        mc.thePlayer.getHealth(),
                        mc.thePlayer.getFoodStats().getFoodLevel(),
                        mc.thePlayer.inventory.currentItem,
                        null));
            } catch (IOException ignored) {}
        }
    }

    private void connectClient(Minecraft mc) {
        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        String name = System.getProperty("myriad.clientBotName", mc.thePlayer.getCommandSenderName());
        try {
            clientSocket = new BrainSocketClient(host, port);
            clientSocket.connect(new WireMessage.Hello(
                    "client-" + name.toLowerCase(),
                    name,
                    WireTypes.BodyKind.HUMAN_CLIENT,
                    "1.7.10",
                    "forge",
                    "observer",
                    Collections.singletonList("human_client")));
        } catch (IOException ignored) {
            clientSocket = null;
        }
    }
}
