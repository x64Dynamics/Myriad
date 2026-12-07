package dev.myriad;

import com.mojang.blaze3d.pipeline.RenderTarget;
import com.mojang.blaze3d.pipeline.TextureTarget;
import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.blaze3d.systems.RenderSystem;
import dev.myriad.wire.BrainSocketClient;
import dev.myriad.wire.WireMessage;
import net.minecraft.client.CameraType;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Screenshot;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;

import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageWriteParam;
import javax.imageio.ImageWriter;
import javax.imageio.stream.ImageOutputStream;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Captures real live 3D OpenGL framebuffer frames for BOTH the primary client AND any
 * other visible player/bot entity (using a dedicated offscreen TextureTarget + temporary
 * camera-entity swap right at the end of GameRenderer.render), encoding JPEG frames off-thread.
 */
public final class FrameStreamer {
    private static volatile RenderTarget activeOffscreenTarget = null;

    public static RenderTarget getActiveOffscreenTarget() {
        return activeOffscreenTarget;
    }

    private volatile boolean enabled = Boolean.parseBoolean(System.getProperty("myriad.autoStream", "true"));
    private volatile int targetFps = Integer.getInteger("myriad.streamFps", 5);
    private volatile int targetWidth = Integer.getInteger("myriad.streamWidth", 640);

    private volatile String focusedEntityName = null;
    private volatile String focusedBotId = null;
    private volatile CameraType focusedCameraType = CameraType.FIRST_PERSON;
    private volatile long focusExpiresAtMs = 0L;

    private TextureTarget offscreenTarget = null;
    private int offscreenW = 0;
    private int offscreenH = 0;
    private boolean reentrantCapturing = false;

    private final AtomicBoolean encodingInFlight = new AtomicBoolean(false);
    private final ExecutorService encoderExec = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "myriad-frame-encoder");
        t.setDaemon(true);
        return t;
    });
    private long lastCaptureMs = 0L;
    private long lastEntityCaptureMs = 0L;
    private long lastRoundRobinMs = 0L;
    private int roundRobinIdx = 0;

    public boolean isEnabled() {
        return enabled;
    }

    public void setEnabled(boolean enabled) {
        this.enabled = enabled;
    }

    public int getTargetFps() {
        return targetFps;
    }

    public void setTargetFps(int fps) {
        this.targetFps = Math.max(1, Math.min(30, fps));
    }

    public int getTargetWidth() {
        return targetWidth;
    }

    public void setTargetWidth(int width) {
        this.targetWidth = Math.max(160, Math.min(1280, width));
    }

    public synchronized void focusEntity(String entityName, String botId, CameraType cameraType) {
        this.focusedEntityName = (entityName == null || entityName.trim().isEmpty()) ? null : entityName.trim();
        this.focusedBotId = (botId == null || botId.trim().isEmpty()) ? null : botId.trim();
        this.focusedCameraType = cameraType != null ? cameraType : CameraType.FIRST_PERSON;
        this.focusExpiresAtMs = System.currentTimeMillis() + 30_000L;
    }

    public synchronized void clearFocus() {
        this.focusedEntityName = null;
        this.focusedBotId = null;
        this.focusExpiresAtMs = 0L;
    }

    public String getFocusedEntityName() {
        return System.currentTimeMillis() <= focusExpiresAtMs ? focusedEntityName : null;
    }

    public List<String> listVisibleEntityNames(Minecraft mc) {
        List<String> names = new ArrayList<>();
        if (mc.level != null) {
            for (Player p : mc.level.players()) {
                names.add(p.getName().getString());
            }
        }
        return names;
    }

    public void captureAndStream(Minecraft mc, BrainSocketClient client, String clientBotId) {
        captureOnRenderFrame(mc, client, clientBotId);
    }

    public void captureOnRenderFrame(Minecraft mc, BrainSocketClient client, String clientBotId) {
        if (reentrantCapturing || !enabled || client == null || !client.isConnected() || mc.getMainRenderTarget() == null) {
            return;
        }
        reentrantCapturing = true;
        try {
            long now = System.currentTimeMillis();
            long intervalMs = Math.max(33L, 1000L / Math.max(1, targetFps));
            boolean canRender3d = mc.isGameLoadFinished()
                    && mc.getOverlay() == null
                    && mc.level != null
                    && mc.player != null
                    && !RenderGate.shouldSkipWorldRender();

            // 1. Prioritize focused other player's 3D OpenGL camera if active & chunks loaded
            String focusName = getFocusedEntityName();
            if (canRender3d && focusName != null) {
                String selfName = mc.player.getName().getString();
                if (!focusName.equalsIgnoreCase(selfName)) {
                    Player targetPlayer = findPlayerByName(mc, focusName);
                    if (targetPlayer != null && now - lastEntityCaptureMs >= Math.max(100L, intervalMs)) {
                        if (encodingInFlight.compareAndSet(false, true)) {
                            lastEntityCaptureMs = now;
                            String tagId = (focusedBotId != null && !focusedBotId.isEmpty())
                                    ? focusedBotId
                                    : ("entity:" + focusName.toLowerCase(Locale.ROOT));
                            if (captureEntityPovAsync(mc, client, targetPlayer, tagId, focusedCameraType, now)) {
                                return;
                            }
                            encodingInFlight.set(false);
                        }
                    }
                }
            }

            // 2. Periodically capture background 3D OpenGL snapshots of other visible players so Multi-Cam tiles stay bright & live
            if (canRender3d && now - lastRoundRobinMs >= 1400L) {
                List<Player> others = new ArrayList<>();
                for (Player p : mc.level.players()) {
                    if (p != mc.player) {
                        others.add(p);
                    }
                }
                if (!others.isEmpty() && encodingInFlight.compareAndSet(false, true)) {
                    lastRoundRobinMs = now;
                    Player next = others.get(Math.floorMod(roundRobinIdx++, others.size()));
                    String tagId = "entity:" + next.getName().getString().toLowerCase(Locale.ROOT);
                    if (captureEntityPovAsync(mc, client, next, tagId, CameraType.FIRST_PERSON, now)) {
                        return;
                    }
                    encodingInFlight.set(false);
                }
            }

            // 3. Stream main client framebuffer
            if (!mc.isGameLoadFinished() || mc.getOverlay() != null) {
                return;
            }
            if (now - lastCaptureMs < intervalMs) {
                return;
            }
            if (!encodingInFlight.compareAndSet(false, true)) {
                return;
            }
            lastCaptureMs = now;
            if (!captureTargetAsync(mc.getMainRenderTarget(), client, clientBotId, now, false)) {
                encodingInFlight.set(false);
            }
        } finally {
            reentrantCapturing = false;
        }
    }

    private Player findPlayerByName(Minecraft mc, String name) {
        if (mc.level == null || name == null) return null;
        for (Player p : mc.level.players()) {
            String pn = p.getName().getString();
            if (pn.equalsIgnoreCase(name) || ("fake-" + pn.toLowerCase(Locale.ROOT)).equalsIgnoreCase(name)) {
                return p;
            }
        }
        return null;
    }

    private void ensureOffscreenTarget(int w, int h) {
        int safeW = Math.max(16, w);
        int safeH = Math.max(16, h);
        if (offscreenTarget == null || offscreenW != safeW || offscreenH != safeH) {
            if (offscreenTarget != null) {
                offscreenTarget.destroyBuffers();
            }
            offscreenTarget = new TextureTarget(safeW, safeH, true, Minecraft.ON_OSX);
            offscreenTarget.setClearColor(0.54f, 0.76f, 0.98f, 1.0f);
            offscreenW = safeW;
            offscreenH = safeH;
        }
    }

    private boolean captureEntityPovAsync(
            Minecraft mc,
            BrainSocketClient client,
            Player targetEntity,
            String targetBotId,
            CameraType camType,
            long captureTs) {
        RenderTarget realMain = mc.getMainRenderTarget();
        if (realMain == null || targetEntity == null || mc.level == null) {
            return false;
        }
        if (!mc.level.isLoaded(targetEntity.blockPosition())) {
            return false;
        }
        ensureOffscreenTarget(realMain.width, realMain.height);

        Entity prevCam = mc.getCameraEntity();
        CameraType prevType = mc.options.getCameraType();
        boolean prevHideGui = mc.options.hideGui;
        boolean prevSmartCull = mc.smartCull;
        var prevHitResult = mc.hitResult;
        Entity prevCrosshairEntity = mc.crosshairPickEntity;
        float prevXRot = targetEntity.getXRot();
        float prevXRotO = targetEntity.xRotO;

        var mvStack = RenderSystem.getModelViewStack();
        mvStack.pushMatrix();
        mvStack.identity();
        RenderSystem.applyModelViewMatrix();
        RenderSystem.backupProjectionMatrix();

        try {
            activeOffscreenTarget = offscreenTarget;
            offscreenTarget.setClearColor(0.54f, 0.76f, 0.98f, 1.0f);
            offscreenTarget.clear(Minecraft.ON_OSX);
            offscreenTarget.bindWrite(true);
            RenderSystem.viewport(0, 0, offscreenTarget.width, offscreenTarget.height);
            RenderSystem.enableDepthTest();
            RenderSystem.depthFunc(515); // GL_LEQUAL
            RenderSystem.depthMask(true);
            RenderSystem.enableCull();
            RenderSystem.colorMask(true, true, true, true);
            RenderSystem.disableBlend();
            RenderSystem.setShaderColor(1.0f, 1.0f, 1.0f, 1.0f);

            if (camType != CameraType.FIRST_PERSON) {
                float clampedPitch = Math.max(-10.0f, Math.min(25.0f, prevXRot));
                if (prevXRot < -15.0f) {
                    clampedPitch = 12.0f;
                }
                targetEntity.setXRot(clampedPitch);
                targetEntity.xRotO = clampedPitch;
            }

            // Disable smart occlusion graph culling temporarily so primary player's occlusion state never culls target's POV
            mc.smartCull = false;
            mc.setCameraEntity(targetEntity);
            mc.options.setCameraType(camType);
            mc.options.hideGui = true;
            mc.gameRenderer.setRenderHand(false);
            mc.gameRenderer.renderLevel(mc.getTimer());

            boolean sent = captureTargetAsync(offscreenTarget, client, targetBotId, captureTs, true);
            if (!sent && camType == CameraType.THIRD_PERSON_BACK) {
                offscreenTarget.clear(Minecraft.ON_OSX);
                offscreenTarget.bindWrite(true);
                RenderSystem.viewport(0, 0, offscreenTarget.width, offscreenTarget.height);
                RenderSystem.enableDepthTest();
                RenderSystem.depthFunc(515);
                RenderSystem.depthMask(true);
                RenderSystem.enableCull();
                RenderSystem.colorMask(true, true, true, true);
                RenderSystem.disableBlend();
                RenderSystem.setShaderColor(1.0f, 1.0f, 1.0f, 1.0f);
                mc.options.setCameraType(CameraType.THIRD_PERSON_FRONT);
                mc.gameRenderer.renderLevel(mc.getTimer());
                sent = captureTargetAsync(offscreenTarget, client, targetBotId, captureTs, true);
            }
            return sent;
        } catch (Throwable t) {
            VersionAdapter.LOGGER.warn("Offscreen entity camera capture failed for {}: {}", targetBotId, t.toString());
            return false;
        } finally {
            activeOffscreenTarget = null;
            targetEntity.setXRot(prevXRot);
            targetEntity.xRotO = prevXRotO;
            mc.smartCull = prevSmartCull;
            mc.setCameraEntity(prevCam != null ? prevCam : mc.player);
            mc.hitResult = prevHitResult;
            mc.crosshairPickEntity = prevCrosshairEntity;
            mc.options.setCameraType(prevType);
            mc.options.hideGui = prevHideGui;
            mc.gameRenderer.setRenderHand(true);
            realMain.bindWrite(true);
            RenderSystem.restoreProjectionMatrix();
            mvStack.popMatrix();
            RenderSystem.applyModelViewMatrix();
        }
    }

    private boolean captureTargetAsync(
            RenderTarget target,
            BrainSocketClient client,
            String streamBotId,
            long captureTs,
            boolean rejectPitchBlack) {
        final int srcW;
        final int srcH;
        final int[] argbPixels;
        try {
            NativeImage raw = Screenshot.takeScreenshot(target);
            srcW = raw.getWidth();
            srcH = raw.getHeight();
            argbPixels = raw.makePixelArray();
            raw.close();
        } catch (Throwable t) {
            VersionAdapter.LOGGER.warn("Screenshot capture failed for {}: {}", streamBotId, t.toString());
            return false;
        }

        if (rejectPitchBlack && argbPixels.length > 0) {
            int step = Math.max(1, argbPixels.length / 256);
            double lumaSum = 0.0;
            int samples = 0;
            for (int i = 0; i < argbPixels.length; i += step) {
                int p = argbPixels[i];
                int r = (p >> 16) & 0xFF;
                int g = (p >> 8) & 0xFF;
                int b = p & 0xFF;
                lumaSum += 0.299 * r + 0.587 * g + 0.114 * b;
                samples++;
            }
            double meanLuma = samples > 0 ? lumaSum / samples : 0.0;
            if (meanLuma < 18.0) {
                VersionAdapter.LOGGER.warn("Rejected dark/clipped offscreen capture for {} (meanLuma={})", streamBotId, meanLuma);
                return false;
            }
        }

        final int outW = Math.min(targetWidth, Math.max(1, srcW));
        final int outH = Math.max(1, Math.round((float) srcH * ((float) outW / (float) Math.max(1, srcW))));

        encoderExec.execute(() -> {
            try {
                BufferedImage srcImg = new BufferedImage(srcW, srcH, BufferedImage.TYPE_INT_RGB);
                srcImg.setRGB(0, 0, srcW, srcH, argbPixels, 0, srcW);

                BufferedImage scaled;
                if (srcW == outW && srcH == outH) {
                    scaled = srcImg;
                } else {
                    scaled = new BufferedImage(outW, outH, BufferedImage.TYPE_INT_RGB);
                    Graphics2D g = scaled.createGraphics();
                    g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR);
                    g.drawImage(srcImg, 0, 0, outW, outH, null);
                    g.dispose();
                }

                byte[] jpegBytes = encodeJpeg(scaled, 0.75f);
                if (client.isConnected() && jpegBytes.length > 0) {
                    client.send(new WireMessage.VideoFrame(streamBotId, outW, outH, "image/jpeg", captureTs, jpegBytes));
                }
            } catch (Throwable ignored) {
            } finally {
                encodingInFlight.set(false);
            }
        });
        return true;
    }

    private static byte[] encodeJpeg(BufferedImage image, float quality) throws Exception {
        ByteArrayOutputStream baos = new ByteArrayOutputStream(32768);
        Iterator<ImageWriter> writers = ImageIO.getImageWritersByFormatName("jpeg");
        if (!writers.hasNext()) {
            ImageIO.write(image, "png", baos);
            return baos.toByteArray();
        }
        ImageWriter writer = writers.next();
        try (ImageOutputStream ios = ImageIO.createImageOutputStream(baos)) {
            writer.setOutput(ios);
            ImageWriteParam param = writer.getDefaultWriteParam();
            if (param.canWriteCompressed()) {
                param.setCompressionMode(ImageWriteParam.MODE_EXPLICIT);
                param.setCompressionQuality(quality);
            }
            writer.write(null, new IIOImage(image, null, null), param);
        } finally {
            writer.dispose();
        }
        return baos.toByteArray();
    }
}
