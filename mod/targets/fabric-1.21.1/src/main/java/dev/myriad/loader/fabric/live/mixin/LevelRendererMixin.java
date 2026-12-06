package dev.myriad.loader.fabric.live.mixin;

import dev.myriad.loader.fabric.live.HeadlessRenderGate;
import net.minecraft.client.renderer.LevelRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(LevelRenderer.class)
public class LevelRendererMixin {
    @Inject(method = {"renderLevel", "method_22710"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$skipLevelRender(CallbackInfo ci) {
        if (HeadlessRenderGate.shouldSkipWorldRender()) {
            ci.cancel();
        }
    }
}
