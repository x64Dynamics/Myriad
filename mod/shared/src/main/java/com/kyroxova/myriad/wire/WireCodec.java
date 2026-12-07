package com.kyroxova.myriad.wire;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

public final class WireCodec {
    public static final int MAX_FRAME_LEN = 16 * 1024 * 1024;

    private WireCodec() {}

    public static final class Writer {
        private final ByteArrayOutputStream baos = new ByteArrayOutputStream(256);
        private final DataOutputStream dos = new DataOutputStream(baos);

        public void writeU8(int v) throws IOException {
            dos.writeByte(v & 0xFF);
        }

        public void writeBool(boolean v) throws IOException {
            dos.writeByte(v ? 1 : 0);
        }

        public void writeU16(int v) throws IOException {
            dos.writeShort(v & 0xFFFF);
        }

        public void writeI16(short v) throws IOException {
            dos.writeShort(v);
        }

        public void writeU32(long v) throws IOException {
            dos.writeInt((int) (v & 0xFFFFFFFFL));
        }

        public void writeI32(int v) throws IOException {
            dos.writeInt(v);
        }

        public void writeU64(long v) throws IOException {
            dos.writeLong(v);
        }

        public void writeI64(long v) throws IOException {
            dos.writeLong(v);
        }

        public void writeF32(float v) throws IOException {
            dos.writeFloat(v);
        }

        public void writeF64(double v) throws IOException {
            dos.writeDouble(v);
        }

        public void writeVarInt(int value) throws IOException {
            int v = value;
            while (true) {
                if ((v & ~0x7F) == 0) {
                    dos.writeByte(v & 0xFF);
                    return;
                }
                dos.writeByte((v & 0x7F) | 0x80);
                v >>>= 7;
            }
        }

        public void writeBytes(byte[] bytes) throws IOException {
            writeVarInt(bytes.length);
            dos.write(bytes);
        }

        public void writeString(String s) throws IOException {
            byte[] utf8 = (s == null ? "" : s).getBytes(StandardCharsets.UTF_8);
            writeBytes(utf8);
        }

        public void writeOptString(String s) throws IOException {
            if (s == null) {
                writeBool(false);
            } else {
                writeBool(true);
                writeString(s);
            }
        }

        public byte[] toByteArray() throws IOException {
            dos.flush();
            return baos.toByteArray();
        }
    }

    public static final class Reader {
        private final DataInputStream dis;

        public Reader(byte[] bytes) {
            this.dis = new DataInputStream(new ByteArrayInputStream(bytes));
        }

        public int readU8() throws IOException {
            return dis.readUnsignedByte();
        }

        public boolean readBool() throws IOException {
            return dis.readUnsignedByte() != 0;
        }

        public int readU16() throws IOException {
            return dis.readUnsignedShort();
        }

        public short readI16() throws IOException {
            return dis.readShort();
        }

        public long readU32() throws IOException {
            return dis.readInt() & 0xFFFFFFFFL;
        }

        public int readI32() throws IOException {
            return dis.readInt();
        }

        public long readU64() throws IOException {
            return dis.readLong();
        }

        public long readI64() throws IOException {
            return dis.readLong();
        }

        public float readF32() throws IOException {
            return dis.readFloat();
        }

        public double readF64() throws IOException {
            return dis.readDouble();
        }

        public int readVarInt() throws IOException {
            int numRead = 0;
            int decoded = 0;
            while (true) {
                int b = dis.readUnsignedByte();
                decoded |= (b & 0x7F) << (7 * numRead);
                numRead++;
                if ((b & 0x80) == 0) {
                    break;
                }
                if (numRead >= 5) {
                    throw new IOException("VarInt exceeds 5 bytes");
                }
            }
            return decoded;
        }

        public byte[] readBytes() throws IOException {
            int len = readVarInt();
            if (len < 0 || len > MAX_FRAME_LEN) {
                throw new IOException("Invalid byte array length: " + len);
            }
            byte[] buf = new byte[len];
            dis.readFully(buf);
            return buf;
        }

        public String readString() throws IOException {
            return new String(readBytes(), StandardCharsets.UTF_8);
        }

        public String readOptString() throws IOException {
            return readBool() ? readString() : null;
        }
    }

    public static byte[] frameMessage(int opcode, byte[] payload) throws IOException {
        int totalLen = 2 + payload.length;
        if (totalLen > MAX_FRAME_LEN) {
            throw new IOException("Frame too large: " + totalLen);
        }
        ByteArrayOutputStream baos = new ByteArrayOutputStream(4 + totalLen);
        DataOutputStream dos = new DataOutputStream(baos);
        dos.writeInt(totalLen);
        dos.writeShort(opcode & 0xFFFF);
        dos.write(payload);
        dos.flush();
        return baos.toByteArray();
    }

    public static void writeFrame(OutputStream out, int opcode, byte[] payload) throws IOException {
        byte[] framed = frameMessage(opcode, payload);
        out.write(framed);
        out.flush();
    }

    public static RawFrame readFrame(InputStream in) throws IOException {
        DataInputStream dis = new DataInputStream(in);
        int totalLen;
        try {
            totalLen = dis.readInt();
        } catch (EOFException e) {
            return null;
        }
        if (totalLen < 2 || totalLen > MAX_FRAME_LEN) {
            throw new IOException("Invalid frame length: " + totalLen);
        }
        byte[] frameBuf = new byte[totalLen];
        dis.readFully(frameBuf);
        int opcode = ((frameBuf[0] & 0xFF) << 8) | (frameBuf[1] & 0xFF);
        byte[] payload = new byte[totalLen - 2];
        System.arraycopy(frameBuf, 2, payload, 0, payload.length);
        return new RawFrame(opcode, payload);
    }

    public static final class RawFrame {
        public final int opcode;
        public final byte[] payload;

        public RawFrame(int opcode, byte[] payload) {
            this.opcode = opcode;
            this.payload = payload;
        }
    }
}
