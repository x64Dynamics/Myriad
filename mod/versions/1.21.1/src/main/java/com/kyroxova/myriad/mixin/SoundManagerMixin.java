package com.kyroxova.myriad.mixin;

import com.kyroxova.myriad.RenderGate;
import net.minecraft.client.sounds.SoundManager;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(SoundManager.class)
public class SoundManagerMixin {
    @Inject(method = {"play", "method_4873"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$muteHeadlessAudio(CallbackInfo ci) {
        if (RenderGate.shouldMuteAudio()) {
            ci.cancel();
        }
    }
}
