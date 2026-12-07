package com.kyroxova.myriad.mixin;

import com.kyroxova.myriad.RenderGate;
import com.kyroxova.myriad.client.ClientSession;
import com.kyroxova.myriad.client.FrameStreamer;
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
        if (RenderGate.shouldSkipWorldRender() && FrameStreamer.getActiveOffscreenTarget() == null) {
            ci.cancel();
        }
    }

    @Inject(method = {"render", "method_3192"}, at = @At("TAIL"), remap = false)
    private void myriad$captureAfterRender(CallbackInfo ci) {
        ClientSession clientMod = ClientSession.getInstance();
        if (clientMod != null) {
            clientMod.onPostRenderFrame(Minecraft.getInstance());
        }
    }
}
