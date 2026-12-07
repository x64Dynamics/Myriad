package dev.myriad.loader.fabric.live.mixin;

import dev.myriad.loader.fabric.live.HeadlessRenderGate;
import dev.myriad.loader.fabric.live.LiveFrameStreamer;
import dev.myriad.loader.fabric.live.MyriadFabricClientMod;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.GameRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(GameRenderer.class)
public class GameRendererMixin {
    @Inject(method = {"renderLevel", "method_3188"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$skipRenderLevel(CallbackInfo ci) {
        if (HeadlessRenderGate.shouldSkipWorldRender() && LiveFrameStreamer.getActiveOffscreenTarget() == null) {
            ci.cancel();
        }
    }

    @Inject(method = {"render", "method_3192"}, at = @At("TAIL"), remap = false)
    private void myriad$captureAfterRender(CallbackInfo ci) {
        MyriadFabricClientMod clientMod = MyriadFabricClientMod.getInstance();
        if (clientMod != null) {
            clientMod.onPostRenderFrame(Minecraft.getInstance());
        }
    }
}
