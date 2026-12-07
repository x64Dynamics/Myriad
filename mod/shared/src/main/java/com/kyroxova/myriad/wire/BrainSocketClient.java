package com.kyroxova.myriad.wire;

import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.atomic.AtomicBoolean;

public final class BrainSocketClient implements Closeable {
    private final String host;
    private final int port;
    private final ConcurrentLinkedQueue<WireMessage.Msg> inbox = new ConcurrentLinkedQueue<>();
    private final AtomicBoolean connected = new AtomicBoolean(false);
    private Socket socket;
    private OutputStream output;
    private Thread readerThread;

    public BrainSocketClient(String host, int port) {
        this.host = host;
        this.port = port;
    }

    public void connect(WireMessage.Hello hello) throws IOException {
        socket = new Socket();
        socket.connect(new InetSocketAddress(host, port), 5000);
        socket.setTcpNoDelay(true);
        output = socket.getOutputStream();
        final InputStream input = socket.getInputStream();
        connected.set(true);

        send(hello);

        readerThread = new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    while (connected.get()) {
                        WireCodec.RawFrame frame = WireCodec.readFrame(input);
                        if (frame == null) {
                            break;
                        }
                        WireMessage.Msg msg = WireMessage.decodePayload(frame.opcode, frame.payload);
                        if (msg != null) {
                            inbox.offer(msg);
                        }
                    }
                } catch (IOException ignored) {
                } finally {
                    connected.set(false);
                }
            }
        }, "myriad-brain-wire-reader");
        readerThread.setDaemon(true);
        readerThread.start();
    }

    public synchronized void send(WireMessage.Msg msg) throws IOException {
        if (!connected.get() || output == null) {
            throw new IOException("BrainSocketClient is not connected");
        }
        WireCodec.writeFrame(output, msg.opcode(), msg.encodePayload());
    }

    public WireMessage.Msg poll() {
        return inbox.poll();
    }

    public boolean isConnected() {
        return connected.get();
    }

    @Override
    public void close() throws IOException {
        connected.set(false);
        if (socket != null) {
            socket.close();
        }
    }
}
