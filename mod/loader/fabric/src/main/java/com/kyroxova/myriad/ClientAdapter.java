package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;
import net.fabricmc.api.ClientModInitializer;

/**
 * Thin Fabric ClientModInitializer delegating client setup to com.kyroxova.myriad.VersionAdapter.
 */
public final class ClientAdapter implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        Platforms.loadVersionBridge().onInitializeClient("fabric");
    }
}
