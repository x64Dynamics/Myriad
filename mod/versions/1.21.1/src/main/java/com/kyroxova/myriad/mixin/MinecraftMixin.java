package com.kyroxova.myriad.mixin;

import com.mojang.blaze3d.pipeline.RenderTarget;
import com.kyroxova.myriad.client.FrameStreamer;
import net.minecraft.client.Minecraft;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

@Mixin(Minecraft.class)
public class MinecraftMixin {
    @Inject(method = {"getMainRenderTarget", "method_1522"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$overrideMainRenderTarget(CallbackInfoReturnable<RenderTarget> cir) {
        RenderTarget override = FrameStreamer.getActiveOffscreenTarget();
        if (override != null) {
            cir.setReturnValue(override);
        }
    }
}
