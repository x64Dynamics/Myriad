package dev.myriad.plugins.folia;

import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import org.bukkit.Location;
import org.bukkit.command.CommandSender;
import org.bukkit.command.defaults.BukkitCommand;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.player.AsyncPlayerChatEvent;
import org.bukkit.plugin.java.JavaPlugin;

import java.io.IOException;
import java.util.Arrays;

/**
 * Region-safe Folia server plugin entrypoint using GlobalRegionScheduler & RegionScheduler
 * (zero global Bukkit scheduler calls on Folia threads).
 */
public final class FoliaMyriadPlugin extends JavaPlugin implements Listener {
    private final FoliaPluginBridge bridge = new FoliaPluginBridge();
    private BrainSocketClient wireClient;

    @Override
    public void onEnable() {
        getServer().getPluginManager().registerEvents(this, this);
        getServer().getCommandMap().register("myriad", new BukkitCommand("myriad") {
            @Override
            public boolean execute(CommandSender sender, String label, String[] args) {
                String text = args.length == 0 ? "status" : String.join(" ", args);
                forwardChat(sender, text);
                return true;
            }
        });
        connectBrain();
        getServer().getGlobalRegionScheduler().runAtFixedRate(this, task -> pollBrain(), 1L, 1L);
        getLogger().info("Project Myriad Folia region-safe plugin enabled.");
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
                    "folia-coord",
                    "ServerCoord",
                    WireTypes.BodyKind.SERVER_PLUGIN,
                    getServer().getMinecraftVersion(),
                    "folia",
                    "coordinator",
                    Arrays.asList("region_scheduler", "chat", "containers")));
        } catch (IOException e) {
            getLogger().warning("Myriad Brain not reachable at " + host + ":" + port);
        }
    }

    private void pollBrain() {
        if (wireClient == null || !wireClient.isConnected()) return;
        WireMessage.Msg msg;
        while ((msg = wireClient.poll()) != null) {
            if (msg instanceof WireMessage.SendChatOut) {
                String txt = ((WireMessage.SendChatOut) msg).message;
                getServer().sendMessage(net.kyori.adventure.text.Component.text("[Myriad] " + txt));
            } else if (msg instanceof WireMessage.MotorCommand) {
                WireMessage.MotorCommand cmd = (WireMessage.MotorCommand) msg;
                if (cmd.pos != null && !getServer().getWorlds().isEmpty()) {
                    Location loc = new Location(getServer().getWorlds().get(0), cmd.pos.x, cmd.pos.y, cmd.pos.z);
                    String rkey = bridge.regionKeyFor(cmd.pos);
                    getServer().getRegionScheduler().execute(this, loc, () ->
                            getLogger().fine("Executed region-safe task " + cmd.actionId + " on region " + rkey));
                }
            }
        }
    }

    private void forwardChat(CommandSender sender, String text) {
        if (wireClient == null || !wireClient.isConnected()) return;
        WireTypes.Vec3d pos = (sender instanceof Player)
                ? new WireTypes.Vec3d(((Player) sender).getLocation().getX(), ((Player) sender).getLocation().getY(), ((Player) sender).getLocation().getZ())
                : new WireTypes.Vec3d(0, 64, 0);
        try {
            wireClient.send(new WireMessage.ChatInbound(sender.getName(), text, false, pos, "minecraft:overworld"));
        } catch (IOException ignored) {
        }
    }

    @EventHandler
    public void onChat(AsyncPlayerChatEvent event) {
        forwardChat(event.getPlayer(), event.getMessage());
    }
}
