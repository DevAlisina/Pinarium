package io.github.devalisina.pinarium;

import java.nio.charset.StandardCharsets;
import java.util.Objects;

/**
 * An independent native simulation session. Create, use and close it on the
 * same thread. For Android applications, use a dedicated worker thread.
 */
public final class PinariumSession implements AutoCloseable {
    public enum RunResult { BUDGET_REACHED, HALTED, RESET_REQUESTED, DEBUG_PAUSED }

    public static final class Clock {
        public final long cycles;
        public final long frequencyHz;
        private Clock(long cycles, long frequencyHz) {
            this.cycles = cycles;
            this.frequencyHz = frequencyHz;
        }
    }

    public static final class AudioSnapshot {
        private final byte[] pcm;
        public final int sampleRate;
        public final long totalFrames;

        private AudioSnapshot(byte[] pcm, int sampleRate, long totalFrames) {
            this.pcm = pcm;
            this.sampleRate = sampleRate;
            this.totalFrames = totalFrames;
        }

        /** Signed 16-bit little-endian mono PCM. */
        public byte[] pcm() { return pcm.clone(); }
    }

    /** Synchronous JSON callback for host-defined virtual hardware. */
    @FunctionalInterface
    public interface ModelHandler { String handle(String requestJson); }
    private static final ThreadLocal<Boolean> IN_CALLBACK = new ThreadLocal<>();
    static final class HostCallback {
        private final ModelHandler handler;
        HostCallback(ModelHandler handler){this.handler=Objects.requireNonNull(handler,"handler");}
        byte[] dispatch(byte[] request){
            IN_CALLBACK.set(Boolean.TRUE);
            try{return utf8(handler.handle(text(request)));}
            finally{IN_CALLBACK.remove();}
        }
    }
    private static void rejectCallback(){
        if(Boolean.TRUE.equals(IN_CALLBACK.get()))throw new IllegalStateException("Session calls are not allowed from a model callback");
    }
    private final Thread owner = Thread.currentThread();
    private long handle;

    private PinariumSession(String circuitJson) {
        rejectCallback();
        handle = NativeBridge.create(utf8(circuitJson));
        if (handle == 0) throw new PinariumException("Native session creation failed");
    }

    public static PinariumSession create(String circuitJson) {
        return new PinariumSession(circuitJson);
    }

    private PinariumSession(String circuitJson,String definitionsJson,ModelHandler handler){
        rejectCallback();
        handle=NativeBridge.createHost(utf8(circuitJson),utf8(definitionsJson),new HostCallback(handler));
        if(handle==0)throw new PinariumException("Native host session creation failed");
    }
    public static PinariumSession create(String circuitJson,String definitionsJson,ModelHandler handler){return new PinariumSession(circuitJson,definitionsJson,handler);}

    public static int abiVersion() { return NativeBridge.abiVersion(); }

    private void checkThread() {
        rejectCallback();
        if (Thread.currentThread() != owner) {
            throw new IllegalStateException("Session must be used on its creating thread");
        }
    }

    private long requireOpen() {
        checkThread();
        if (handle == 0) throw new IllegalStateException("Session is closed");
        return handle;
    }

    private static byte[] utf8(String text) {
        Objects.requireNonNull(text, "text");
        if (text.indexOf(0) >= 0) throw new IllegalArgumentException("Embedded NUL");
        return text.getBytes(StandardCharsets.UTF_8);
    }

    private static String text(byte[] bytes) {
        return new String(bytes, StandardCharsets.UTF_8);
    }

    public void loadRom(byte[] rom) {
        NativeBridge.loadRom(requireOpen(), Objects.requireNonNull(rom, "rom"));
    }

    public void writeFlash(long offset, byte[] data) {
        if (offset < 0) throw new IllegalArgumentException("Negative flash offset");
        NativeBridge.writeFlash(requireOpen(), offset, Objects.requireNonNull(data, "data"));
    }

    public void boot() { NativeBridge.boot(requireOpen()); }

    public RunResult run(long budget) {
        if (budget <= 0) throw new IllegalArgumentException("Budget must be positive");
        switch (NativeBridge.run(requireOpen(), budget)) {
            case 0: return RunResult.BUDGET_REACHED;
            case 1: return RunResult.HALTED;
            case 2: return RunResult.RESET_REQUESTED;
            case 3: return RunResult.DEBUG_PAUSED;
            default: throw new AssertionError("Unexpected native run status");
        }
    }

    public void pause() { NativeBridge.pause(requireOpen()); }
    public void resume() { NativeBridge.resume(requireOpen()); }
    public void stop() { NativeBridge.stop(requireOpen()); }

    /** Reset the guest and return its unsigned reset cause. */
    public long reset() { return NativeBridge.reset(requireOpen()); }

    public Clock clock() {
        long[] values = NativeBridge.clock(requireOpen());
        return new Clock(values[0], values[1]);
    }

    public void setParameter(String componentId, String parameter, String jsonValue) {
        NativeBridge.setParameter(requireOpen(), utf8(componentId), utf8(parameter), utf8(jsonValue));
    }

    /** Execute a debugger request and return its JSON result. */
    public String debug(String requestJson) { return text(NativeBridge.debug(requireOpen(), utf8(requestJson))); }

    /** Configure an isolated virtual radio or exchange BLE peer commands. */
    public String network(String requestJson, byte[] firmwareElf) { return text(NativeBridge.network(requireOpen(),utf8(requestJson),Objects.requireNonNull(firmwareElf,"firmwareElf"))); }
    public String network(String requestJson) { return network(requestJson,new byte[0]); }

    public String snapshot() { return text(NativeBridge.snapshot(requireOpen())); }
    public String capabilities() { return text(NativeBridge.capabilities(requireOpen())); }
    public String takeEvents() { return text(NativeBridge.takeEvents(requireOpen())); }
    public byte[] takeUart() { return NativeBridge.takeUart(requireOpen()); }

    /** Returns the number of bytes accepted by the UART input queue. */
    public int sendUart(int port, byte[] data) {
        if (port < 0) throw new IllegalArgumentException("Negative UART port");
        return NativeBridge.sendUart(requireOpen(), port, Objects.requireNonNull(data, "data"));
    }

    /** Submit interleaved stereo samples; returns the accepted stereo frame count. */
    public int pushPcm(int port, short[] samples) {
        Objects.requireNonNull(samples, "samples");
        if (port < 0 || (samples.length & 1) != 0) {
            throw new IllegalArgumentException("Invalid PCM port or incomplete stereo frame");
        }
        return NativeBridge.pushPcm(requireOpen(), port, samples);
    }

    public AudioSnapshot audioSnapshot() {
        long[] metadata = new long[2];
        byte[] pcm = NativeBridge.audioSnapshot(requireOpen(), metadata);
        return new AudioSnapshot(pcm, (int) metadata[0], metadata[1]);
    }

    @Override public void close() {
        checkThread();
        if (handle != 0) {
            long current = handle;
            handle = 0;
            NativeBridge.destroy(current);
        }
    }
}
