package dev.myriad.plugins.spigot;

import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.player.AsyncPlayerChatEvent;
import org.bukkit.plugin.java.JavaPlugin;

import java.io.IOException;
import java.util.Arrays;

/**
 * Full Spigot / Bukkit Server Plugin entrypoint connecting to Central Rust Brain over binary wire.
 */
public final class SpigotMyriadPlugin extends JavaPlugin implements Listener {
    private final SpigotPluginBridge bridge = new SpigotPluginBridge();
    private BrainSocketClient wireClient;

    @Override
    public void onEnable() {
        getServer().getPluginManager().registerEvents(this, this);
        connectBrain();
        getServer().getScheduler().runTaskTimer(this, this::pollBrain, 1L, 1L);
        getLogger().info("Project Myriad Spigot plugin enabled.");
    }

    @Override
    public void onDisable() {
        if (wireClient != null) {
            try {
                wireClient.close();
            } catch (IOException ignored) {
            }
            wireClient = null;
        }
    }

    private void connectBrain() {
        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        try {
            wireClient = new BrainSocketClient(host, port);
            wireClient.connect(new WireMessage.Hello(
                    "spigot-coord",
                    "ServerCoord",
                    WireTypes.BodyKind.SERVER_PLUGIN,
                    getServer().getBukkitVersion(),
                    "spigot",
                    "coordinator",
                    Arrays.asList("chat", "containers")));
        } catch (IOException e) {
            getLogger().warning("Myriad Brain not reachable at " + host + ":" + port);
        }
    }

    private void pollBrain() {
        if (wireClient == null || !wireClient.isConnected()) {
            return;
        }
        WireMessage.Msg msg;
        while ((msg = wireClient.poll()) != null) {
            if (msg instanceof WireMessage.SendChatOut) {
                getServer().broadcastMessage("§b[Myriad]§r " + ((WireMessage.SendChatOut) msg).message);
            }
        }
    }

    @EventHandler
    public void onPlayerChat(AsyncPlayerChatEvent event) {
        if (wireClient == null || !wireClient.isConnected()) return;
        Player p = event.getPlayer();
        try {
            wireClient.send(new WireMessage.ChatInbound(
                    p.getName(),
                    event.getMessage(),
                    false,
                    new WireTypes.Vec3d(p.getLocation().getX(), p.getLocation().getY(), p.getLocation().getZ()),
                    p.getWorld().getName()));
        } catch (IOException ignored) {
        }
    }

    @Override
    public boolean onCommand(CommandSender sender, Command command, String label, String[] args) {
        if (!"myriad".equalsIgnoreCase(command.getName())) return false;
        String text = String.join(" ", args);
        if (text.isEmpty() || "status".equalsIgnoreCase(text)) {
            sender.sendMessage("§6[Myriad Spigot]§r Brain connected=" + (wireClient != null && wireClient.isConnected())
                    + ", activeNpcs=" + bridge.activeNpcCount());
            return true;
        }
        if (wireClient != null && wireClient.isConnected()) {
            WireTypes.Vec3d pos = (sender instanceof Player)
                    ? new WireTypes.Vec3d(((Player) sender).getLocation().getX(), ((Player) sender).getLocation().getY(), ((Player) sender).getLocation().getZ())
                    : new WireTypes.Vec3d(0, 64, 0);
            try {
                wireClient.send(new WireMessage.ChatInbound(sender.getName(), text, false, pos, "minecraft:overworld"));
            } catch (IOException ignored) {
            }
        }
        return true;
    }
}
