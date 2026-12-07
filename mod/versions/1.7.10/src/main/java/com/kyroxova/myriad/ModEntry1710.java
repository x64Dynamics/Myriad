package com.kyroxova.myriad;

import cpw.mods.fml.common.FMLCommonHandler;
import cpw.mods.fml.common.Mod;
import cpw.mods.fml.common.event.FMLInitializationEvent;
import cpw.mods.fml.common.event.FMLServerStartingEvent;
import cpw.mods.fml.common.event.FMLServerStoppingEvent;

@Mod(
        modid = "myriad",
        name = "Project Myriad",
        version = "0.1.0",
        acceptableRemoteVersions = "*"
)
public class ModEntry1710 {
    private final VersionAdapter adapter = new VersionAdapter();

    @Mod.EventHandler
    public void init(FMLInitializationEvent event) {
        adapter.onInitialize("forge");
        if (FMLCommonHandler.instance().getSide().isClient()) {
            adapter.onInitializeClient("forge");
        }
    }

    @Mod.EventHandler
    public void onServerStarting(FMLServerStartingEvent event) {
        ServerCoordinator1710.instance().onServerStarting(event);
    }

    @Mod.EventHandler
    public void onServerStopping(FMLServerStoppingEvent event) {
        ServerCoordinator1710.instance().onServerStopping();
    }
}
