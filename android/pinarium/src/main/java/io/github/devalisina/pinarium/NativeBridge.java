package io.github.devalisina.pinarium;

final class NativeBridge {
    static {
        System.loadLibrary("pinarium");
        System.loadLibrary("pinarium_jni");
        int abi = abiVersion();
        if (abi != 1) throw new UnsatisfiedLinkError("Unsupported Pinarium ABI: " + abi);
    }

    private NativeBridge() {}
    static native int abiVersion();
    static native long create(byte[] circuit);
    static native long createHost(byte[] circuit, byte[] definitions, PinariumSession.HostCallback callback);
    static native void destroy(long handle);
    static native void loadRom(long handle, byte[] data);
    static native void writeFlash(long handle, long offset, byte[] data);
    static native void boot(long handle);
    static native int run(long handle, long budget);
    static native void pause(long handle);
    static native void resume(long handle);
    static native void stop(long handle);
    static native long reset(long handle);
    static native long[] clock(long handle);
    static native void setParameter(long handle, byte[] id, byte[] key, byte[] value);
    static native byte[] debug(long handle, byte[] request);
    static native byte[] network(long handle, byte[] request, byte[] data);
    static native byte[] snapshot(long handle);
    static native byte[] capabilities(long handle);
    static native byte[] takeEvents(long handle);
    static native byte[] takeUart(long handle);
    static native int sendUart(long handle, int port, byte[] data);
    static native int pushPcm(long handle, int port, short[] samples);
    static native byte[] audioSnapshot(long handle, long[] metadata);
}
