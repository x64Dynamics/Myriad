package dev.myriad.loader.fabric.live;

import com.mojang.blaze3d.platform.NativeImage;
import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.WireMessage;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Screenshot;

import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageWriteParam;
import javax.imageio.ImageWriter;
import javax.imageio.stream.ImageOutputStream;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.util.Iterator;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Captures real live OpenGL framebuffer frames from the Minecraft client on the render thread
 * using NativeImage.makePixelArray() and JPEG-encodes/streams them over BrainSocketClient
 * on a dedicated background daemon executor without stalling game frames.
 */
public final class LiveFrameStreamer {
    private volatile boolean enabled = Boolean.parseBoolean(System.getProperty("myriad.autoStream", "true"));
    private volatile int targetFps = Integer.getInteger("myriad.streamFps", 5);
    private volatile int targetWidth = Integer.getInteger("myriad.streamWidth", 640);

    private final AtomicBoolean encodingInFlight = new AtomicBoolean(false);
    private final ExecutorService encoderExec = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "myriad-frame-encoder");
        t.setDaemon(true);
        return t;
    });
    private long lastCaptureMs = 0L;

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

    public void captureAndStream(Minecraft mc, BrainSocketClient client, String botId) {
        if (!enabled || client == null || !client.isConnected() || mc.getMainRenderTarget() == null) {
            return;
        }
        long now = System.currentTimeMillis();
        long intervalMs = Math.max(33L, 1000L / Math.max(1, targetFps));
        if (now - lastCaptureMs < intervalMs) {
            return;
        }
        if (!encodingInFlight.compareAndSet(false, true)) {
            return;
        }
        lastCaptureMs = now;

        final int srcW;
        final int srcH;
        final int[] argbPixels;
        try {
            NativeImage raw = Screenshot.takeScreenshot(mc.getMainRenderTarget());
            srcW = raw.getWidth();
            srcH = raw.getHeight();
            argbPixels = raw.makePixelArray();
            raw.close();
        } catch (Throwable t) {
            encodingInFlight.set(false);
            return;
        }

        final int outW = Math.min(targetWidth, Math.max(1, srcW));
        final int outH = Math.max(1, Math.round((float) srcH * ((float) outW / (float) Math.max(1, srcW))));
        final long captureTs = now;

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

                byte[] jpegBytes = encodeJpeg(scaled, 0.72f);
                if (client.isConnected() && jpegBytes.length > 0) {
                    client.send(new WireMessage.VideoFrame(botId, outW, outH, "image/jpeg", captureTs, jpegBytes));
                }
            } catch (Throwable ignored) {
            } finally {
                encodingInFlight.set(false);
            }
        });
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
