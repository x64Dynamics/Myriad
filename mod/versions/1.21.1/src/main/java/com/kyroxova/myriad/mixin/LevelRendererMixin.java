package com.kyroxova.myriad.mixin;

import com.kyroxova.myriad.RenderGate;
import net.minecraft.client.renderer.LevelRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(LevelRenderer.class)
public class LevelRendererMixin {
    @Inject(method = {"renderLevel", "method_22710"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$skipLevelRender(CallbackInfo ci) {
        if (RenderGate.shouldSkipWorldRender()) {
            ci.cancel();
        }
    }
}
