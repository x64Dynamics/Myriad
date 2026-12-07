package com.kyroxova.myriad.mixin;

import com.mojang.authlib.minecraft.UserApiService;
import com.mojang.authlib.yggdrasil.YggdrasilAuthenticationService;
import com.mojang.blaze3d.pipeline.RenderTarget;
import com.kyroxova.myriad.client.FrameStreamer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.main.GameConfig;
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

    @Inject(method = {"createUserApiService", "method_31382"}, at = @At("HEAD"), cancellable = true, remap = false)
    private void myriad$skipOfflineUserApiLookup(
            YggdrasilAuthenticationService authService,
            GameConfig gameConfig,
            CallbackInfoReturnable<UserApiService> cir) {
        String token = (gameConfig != null && gameConfig.user != null && gameConfig.user.user != null)
                ? gameConfig.user.user.getAccessToken()
                : null;
        if (token == null) {
            cir.setReturnValue(UserApiService.OFFLINE);
            return;
        }
        String trimmed = token.trim();
        if (trimmed.isEmpty()
                || "0".equals(trimmed)
                || "offline".equalsIgnoreCase(trimmed)
                || "fabric".equalsIgnoreCase(trimmed)
                || trimmed.length() < 32) {
            cir.setReturnValue(UserApiService.OFFLINE);
        }
    }
}
