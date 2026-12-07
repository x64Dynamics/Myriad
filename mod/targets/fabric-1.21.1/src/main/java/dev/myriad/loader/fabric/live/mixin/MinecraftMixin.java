package dev.myriad.loader.fabric.live.mixin;

import com.mojang.blaze3d.pipeline.RenderTarget;
import dev.myriad.loader.fabric.live.LiveFrameStreamer;
import net.minecraft.client.Minecraft;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

@Mixin(Minecraft.class)
public class MinecraftMixin {
    @Inject(method = {"getMainRenderTarget", "method_1522"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$overrideMainRenderTarget(CallbackInfoReturnable<RenderTarget> cir) {
        RenderTarget override = LiveFrameStreamer.getActiveOffscreenTarget();
        if (override != null) {
            cir.setReturnValue(override);
        }
    }
}
