package dev.myriad.shared;

import static org.junit.jupiter.api.Assertions.*;

import dev.myriad.shared.bootstrap.MyriadConfig;
import dev.myriad.shared.bootstrap.MyriadRuntime;
import dev.myriad.shared.motor.EmergencyReflexes;
import dev.myriad.shared.motor.HumanKinematics;
import dev.myriad.shared.motor.PacedContainerDriver;
import dev.myriad.shared.motor.WaypointFollower;
import dev.myriad.shared.qol.ChestSortPlanner;
import dev.myriad.shared.qol.MouseTweaksHelper;
import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireCodec;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.net.ServerSocket;
import java.net.Socket;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Properties;
import org.junit.jupiter.api.Test;

public class SharedCoreTests {

    private static byte[] readAll(File f) throws IOException {
        try (FileInputStream fis = new FileInputStream(f);
             ByteArrayOutputStream baos = new ByteArrayOutputStream()) {
            byte[] buf = new byte[4096];
            int n;
            while ((n = fis.read(buf)) != -1) {
                baos.write(buf, 0, n);
            }
            return baos.toByteArray();
        }
    }

    @Test
    public void varIntRoundTripsNegativeAndExtremeValues() throws IOException {
        int[] vals = new int[] { 0, 1, -1, 127, 128, -64, -2048, Integer.MAX_VALUE, Integer.MIN_VALUE };
        WireCodec.Writer w = new WireCodec.Writer();
        for (int v : vals) {
            w.writeVarInt(v);
        }
        WireCodec.Reader r = new WireCodec.Reader(w.toByteArray());
        for (int expected : vals) {
            assertEquals(expected, r.readVarInt());
        }
    }

    @Test
    public void goldenRustWireFixturesMatchJavaCodecByteForByte() throws IOException {
        File fixDir = new File("../../wire/fixtures").getCanonicalFile();
        if (!fixDir.isDirectory()) {
            fixDir = new File("../wire/fixtures").getCanonicalFile();
        }
        assertTrue(fixDir.isDirectory(), "Missing Rust wire/fixtures dir at " + fixDir);

        WireMessage.Msg hello = WireMessage.decodeFrame(readAll(new File(fixDir, "hello.bin")));
        assertTrue(hello instanceof WireMessage.Hello);
        WireMessage.Hello h = (WireMessage.Hello) hello;
        assertEquals("Kingo", h.botName);
        assertEquals("1.20.1", h.mcVersion);
        assertEquals("forge", h.loader);
        assertEquals(WireTypes.BodyKind.HEADLESS_MODDED_CLIENT, h.bodyKind);
        assertArrayEquals(
                readAll(new File(fixDir, "hello.bin")),
                WireCodec.frameMessage(h.opcode(), h.encodePayload()));

        WireMessage.Msg welcome = WireMessage.decodeFrame(readAll(new File(fixDir, "welcome.bin")));
        assertTrue(welcome instanceof WireMessage.Welcome);
        assertEquals("personal_proactive", ((WireMessage.Welcome) welcome).autonomyProfile);

        WireMessage.Msg chat = WireMessage.decodeFrame(readAll(new File(fixDir, "chat.bin")));
        assertTrue(chat instanceof WireMessage.ChatInbound);
        WireMessage.ChatInbound ci = (WireMessage.ChatInbound) chat;
        assertEquals("my inventory is full can someone come to me", ci.message);
        assertNotNull(ci.senderPos);
        assertArrayEquals(
                readAll(new File(fixDir, "chat.bin")),
                WireCodec.frameMessage(ci.opcode(), ci.encodePayload()));

        WireMessage.Msg path = WireMessage.decodeFrame(readAll(new File(fixDir, "waypoint_path.bin")));
        assertTrue(path instanceof WireMessage.SetWaypointPath);
        assertEquals(2, ((WireMessage.SetWaypointPath) path).nodes.size());

        WireMessage.Msg clicks = WireMessage.decodeFrame(readAll(new File(fixDir, "container_clicks.bin")));
        assertTrue(clicks instanceof WireMessage.ContainerClickBatch);
        assertEquals(2, ((WireMessage.ContainerClickBatch) clicks).ops.size());

        WireMessage.Msg inv = WireMessage.decodeFrame(readAll(new File(fixDir, "inventory_snapshot.bin")));
        assertTrue(inv instanceof WireMessage.InventorySnapshot);
        assertEquals(
                "minecraft:diamond_pickaxe",
                ((WireMessage.InventorySnapshot) inv).playerSlots.get(0).itemId);
    }

    @Test
    public void builtInQolSortMouseTweaksAndHumanKinematicsWork() {
        List<WireTypes.ItemStackWire> raw = Arrays.asList(
                new WireTypes.ItemStackWire((short) 0, "minecraft:iron_ingot", 20, 64, 0, 0, "ores_metals", null, null),
                new WireTypes.ItemStackWire((short) 1, "minecraft:oak_log", 10, 64, 0, 0, "building", null, null),
                new WireTypes.ItemStackWire((short) 2, "minecraft:iron_ingot", 44, 64, 0, 0, "ores_metals", null, null));
        List<WireTypes.ItemStackWire> sorted = ChestSortPlanner.mergeAndSort(raw, ChestSortPlanner.SortMode.BY_CATEGORY);
        assertEquals(2, sorted.size());
        assertEquals("minecraft:oak_log", sorted.get(0).itemId);
        assertEquals(64, sorted.get(1).count);

        int[] split = MouseTweaksHelper.computeEvenSplit(65, 8);
        assertEquals(9, split[0]);
        assertEquals(8, split[1]);

        WireTypes.KinematicsPolicy policy = WireTypes.KinematicsPolicy.defaults();
        float[] step = HumanKinematics.stepToward(0.0f, 0.0f, 175.0f, -80.0f, policy);
        assertTrue(Math.abs(step[0]) <= policy.maxYawDegPerTick + 0.01f);
        assertTrue(Math.abs(step[1]) <= policy.maxPitchDegPerTick + 0.01f);
    }

    @Test
    public void pacedContainerDriverAndLoopbackSocketRuntimeWork() throws Exception {
        final List<WireTypes.ContainerClickOp> executed = new ArrayList<>();
        final boolean[] strippedHeadless = new boolean[] { false };

        MyriadPlatforms.WorldPlatform world = new MyriadPlatforms.WorldPlatform() {
            @Override public String getDimensionId() { return "minecraft:overworld"; }
            @Override public WireTypes.PaletteEntry getBlockAt(WireTypes.BlockPos pos) {
                return new WireTypes.PaletteEntry("minecraft:air", WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE, 0);
            }
            @Override public int getRedstonePowerAt(WireTypes.BlockPos pos) { return 0; }
            @Override public boolean hasLineOfSight(WireTypes.Vec3d eye, WireTypes.BlockPos target) { return true; }
        };

        MyriadPlatforms.BotBodyPlatform body = new MyriadPlatforms.BotBodyPlatform() {
            float yaw = 0f, pitch = 0f;
            @Override public String getBotId() { return "java-kingo"; }
            @Override public String getBotName() { return "Kingo"; }
            @Override public WireTypes.Vec3d getPosition() { return new WireTypes.Vec3d(0.5, 64.0, 0.5); }
            @Override public WireTypes.Vec3d getVelocity() { return new WireTypes.Vec3d(0, 0, 0); }
            @Override public float getYaw() { return yaw; }
            @Override public float getPitch() { return pitch; }
            @Override public float getHealth() { return 20f; }
            @Override public int getFoodLevel() { return 20; }
            @Override public int getSelectedHotbarSlot() { return 0; }
            @Override public void setLookAngles(float y, float p) { yaw = y; pitch = p; }
            @Override public void moveInput(float f, float s, boolean j, boolean sp, boolean sn) {}
            @Override public void selectHotbarSlot(int slot) {}
            @Override public boolean digBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face) { return true; }
            @Override public boolean placeBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face, String st) { return true; }
            @Override public boolean interactFace(WireTypes.BlockPos pos, WireTypes.BlockFace face) { return true; }
            @Override public void sendChat(String message) {}
        };

        MyriadPlatforms.ContainerPlatform containers = new MyriadPlatforms.ContainerPlatform() {
            @Override public int getOpenContainerId() { return 1; }
            @Override public String getOpenContainerTitle() { return "Chest"; }
            @Override public List<WireTypes.ItemStackWire> snapshotPlayerSlots() { return Collections.emptyList(); }
            @Override public List<WireTypes.ItemStackWire> snapshotContainerSlots() { return Collections.emptyList(); }
            @Override public void executeClick(int cid, WireTypes.ContainerClickOp op) { executed.add(op); }
        };

        MyriadPlatforms.ModpackIntrospector intro = new MyriadPlatforms.ModpackIntrospector() {
            @Override public String getMinecraftVersion() { return "1.20.1"; }
            @Override public String getLoaderName() { return "forge"; }
            @Override public List<WireTypes.RecipeEntryWire> dumpRecipes(int max) { return Collections.emptyList(); }
            @Override public List<String> detectInstalledIntegrations() { return Arrays.asList("jei", "ftbquests"); }
        };

        MyriadPlatforms.HeadlessClientPlatform headless = new MyriadPlatforms.HeadlessClientPlatform() {
            @Override public boolean isHeadlessRequested() { return true; }
            @Override public void stripRenderingAndAudio() { strippedHeadless[0] = true; }
        };

        try (ServerSocket srv = new ServerSocket(0)) {
            int port = srv.getLocalPort();
            Thread brainThread = new Thread(new Runnable() {
                @Override
                public void run() {
                    try (Socket s = srv.accept()) {
                        WireCodec.RawFrame f = WireCodec.readFrame(s.getInputStream());
                        assertNotNull(f);
                        assertEquals(WireMessage.OP_HELLO, f.opcode);
                        WireMessage.Welcome w = new WireMessage.Welcome(
                                "s1", "personal_proactive", WireTypes.KinematicsPolicy.defaults());
                        WireCodec.writeFrame(s.getOutputStream(), w.opcode(), w.encodePayload());
                        WireMessage.ContainerClickBatch batch = new WireMessage.ContainerClickBatch(
                                1L, 1, Arrays.asList(new WireTypes.ContainerClickOp((short) 0, 0, 1, 90)));
                        WireCodec.writeFrame(s.getOutputStream(), batch.opcode(), batch.encodePayload());
                        Thread.sleep(200);
                    } catch (Exception ignored) {
                    }
                }
            });
            brainThread.start();

            Properties props = new Properties();
            props.setProperty("headless", "true");
            props.setProperty("brainHost", "127.0.0.1");
            props.setProperty("brainPort", String.valueOf(port));
            MyriadConfig cfg = MyriadConfig.fromProperties(props);

            MyriadRuntime rt = new MyriadRuntime(cfg, world, body, containers, intro, headless, null);
            rt.start();
            assertTrue(strippedHeadless[0]);

            long deadline = System.currentTimeMillis() + 2000;
            while (System.currentTimeMillis() < deadline && executed.isEmpty()) {
                rt.onGameTick(System.currentTimeMillis());
                Thread.sleep(50);
            }
            assertEquals(1, executed.size());
            assertFalse(EmergencyReflexes.checkAndReact(body, world, Collections.<WireTypes.ItemStackWire>emptyList()));
            rt.shutdown();
            brainThread.join(1000);
        }

        PacedContainerDriver drv = new PacedContainerDriver();
        assertEquals(0, drv.pendingCount());
    }

    @Test
    public void miniJsonAndUniversalWireMessagesRoundTrip() throws Exception {
        java.util.Map<String, Object> payload = new java.util.LinkedHashMap<>();
        payload.put("x", 142.5);
        payload.put("y", 88);
        payload.put("button", 0);
        payload.put("label", "Create New World");
        String json = dev.myriad.shared.wire.MiniJson.stringify(payload);
        java.util.Map<String, Object> parsed = dev.myriad.shared.wire.MiniJson.parseObject(json);
        assertEquals(142.5, dev.myriad.shared.wire.MiniJson.getDouble(parsed, "x", 0.0), 0.01);
        assertEquals(88, dev.myriad.shared.wire.MiniJson.getInt(parsed, "y", 0));
        assertEquals("Create New World", dev.myriad.shared.wire.MiniJson.getString(parsed, "label", ""));

        WireMessage.UniversalCommand cmd = new WireMessage.UniversalCommand(77L, "gui.click_xy", json);
        WireMessage.Msg decCmd = WireMessage.decodeFrame(WireCodec.frameMessage(cmd.opcode(), cmd.encodePayload()));
        assertTrue(decCmd instanceof WireMessage.UniversalCommand);
        assertEquals("gui.click_xy", ((WireMessage.UniversalCommand) decCmd).actionKind);

        WireMessage.UniversalState st = new WireMessage.UniversalState("client-1", 77L, "gui", json);
        WireMessage.Msg decSt = WireMessage.decodeFrame(WireCodec.frameMessage(st.opcode(), st.encodePayload()));
        assertTrue(decSt instanceof WireMessage.UniversalState);
        assertEquals("gui", ((WireMessage.UniversalState) decSt).stateKind);

        byte[] jpeg = new byte[] { (byte) 0xFF, (byte) 0xD8, 1, 2, 3 };
        WireMessage.VideoFrame vf = new WireMessage.VideoFrame("client-1", 480, 270, "image/jpeg", 9999L, jpeg);
        WireMessage.Msg decVf = WireMessage.decodeFrame(WireCodec.frameMessage(vf.opcode(), vf.encodePayload()));
        assertTrue(decVf instanceof WireMessage.VideoFrame);
        assertArrayEquals(jpeg, ((WireMessage.VideoFrame) decVf).frameBytes);
    }

    @Test
    public void waypointFollowerTurnsInPlaceBeforeForwardAndConvergesWithoutOrbiting() {
        final double[] state = new double[] { 0.5, 64.0, 0.5 };
        final float[] look = new float[] { 0.0f, 0.0f }; // facing +Z initially
        final float[] lastMove = new float[] { 0.0f, 0.0f, 0.0f }; // fwd, strafe, jump

        MyriadPlatforms.BotBodyPlatform body = new MyriadPlatforms.BotBodyPlatform() {
            @Override public String getBotId() { return "test-bot"; }
            @Override public String getBotName() { return "Kyro"; }
            @Override public WireTypes.Vec3d getPosition() { return new WireTypes.Vec3d(state[0], state[1], state[2]); }
            @Override public WireTypes.Vec3d getVelocity() { return new WireTypes.Vec3d(0, 0, 0); }
            @Override public float getYaw() { return look[0]; }
            @Override public float getPitch() { return look[1]; }
            @Override public float getHealth() { return 20f; }
            @Override public int getFoodLevel() { return 20; }
            @Override public int getSelectedHotbarSlot() { return 0; }
            @Override public void setLookAngles(float y, float p) { look[0] = y; look[1] = p; }
            @Override public void moveInput(float f, float s, boolean j, boolean sp, boolean sn) {
                lastMove[0] = f;
                lastMove[1] = s;
                lastMove[2] = j ? 1.0f : 0.0f;
                double rad = Math.toRadians(look[0]);
                double speed = sp ? 0.28 : 0.21;
                state[0] += (-Math.sin(rad) * f - Math.cos(rad) * s) * speed;
                state[2] += (Math.cos(rad) * f - Math.sin(rad) * s) * speed;
                if (j) {
                    state[1] = 65.0;
                }
            }
            @Override public void selectHotbarSlot(int slot) {}
            @Override public boolean digBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face) { return true; }
            @Override public boolean placeBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face, String st) { return true; }
            @Override public boolean interactFace(WireTypes.BlockPos pos, WireTypes.BlockFace face) { return true; }
            @Override public void sendChat(String message) {}
        };

        WaypointFollower follower = new WaypointFollower();
        // Target is directly behind bot (-Z) and 1 block higher (y=65)
        follower.setPath(Arrays.asList(
                new WireTypes.WaypointNode(new WireTypes.BlockPos(0, 65, -4), 0, 0f, 0f, null),
                new WireTypes.WaypointNode(new WireTypes.BlockPos(0, 65, -8), 0, 0f, 0f, null)));
        WireTypes.KinematicsPolicy policy = WireTypes.KinematicsPolicy.defaults();

        // First tick: waypoint is 180 deg behind bot -> forward MUST be 0 (turn in place, no circling!)
        follower.tick(body, policy);
        assertEquals(0.0f, lastMove[0], 0.001f);
        assertTrue(lastMove[2] > 0.5f, "Should trigger jump when target is 1 block higher");

        // Run up to 120 ticks and verify smooth arrival at final waypoint (0.5, 65.0, -8.5)
        for (int i = 0; i < 120 && follower.remainingWaypoints() > 0; i++) {
            follower.tick(body, policy);
        }
        assertEquals(0, follower.remainingWaypoints());
        double dist = Math.sqrt((state[0] - 0.5) * (state[0] - 0.5) + (state[2] + 7.5) * (state[2] + 7.5));
        assertTrue(dist < 1.2, "Bot should converge cleanly without orbiting, dist=" + dist);
    }
}
