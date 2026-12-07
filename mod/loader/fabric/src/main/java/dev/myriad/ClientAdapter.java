package dev.myriad;

import dev.myriad.spi.Platforms;
import net.fabricmc.api.ClientModInitializer;

/**
 * Thin Fabric ClientModInitializer delegating client setup to dev.myriad.VersionAdapter.
 */
public final class ClientAdapter implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        Platforms.loadVersionBridge().onInitializeClient("fabric");
    }
}
