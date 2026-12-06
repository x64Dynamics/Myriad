package dev.myriad.loader.fabric.live.mixin;

import dev.myriad.loader.fabric.live.HeadlessRenderGate;
import net.minecraft.client.sounds.SoundManager;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(SoundManager.class)
public class SoundManagerMixin {
    @Inject(method = {"play", "method_4873"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$muteHeadlessAudio(CallbackInfo ci) {
        if (HeadlessRenderGate.shouldMuteAudio()) {
            ci.cancel();
        }
    }
}
