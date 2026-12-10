import io.github.devalisina.pinarium.PinariumException;
import io.github.devalisina.pinarium.PinariumSession;
import java.util.concurrent.atomic.AtomicReference;

public final class HostSmoke {
    private static void require(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }
    private static void expect(Class<? extends Throwable> type, Runnable action) {
        try {
            action.run();
        } catch (Throwable t) {
            if (type.isInstance(t)) return;
            throw new AssertionError("Unexpected exception", t);
        }
        throw new AssertionError("Expected " + type.getName());
    }
    public static void main(String[] args) throws Exception {
        require(PinariumSession.abiVersion() == 1, "ABI");
        expect(PinariumException.class, () -> PinariumSession.create("{}"));
        String circuit = "{\"board\":\"esp32-s3\",\"components\":[{\"id\":\"کلید\",\"model\":{\"type\":\"button\"}}],\"connections\":[[\"کلید.OUT\",\"esp32.GPIO4\"]]}";
        PinariumSession session = PinariumSession.create(circuit);
        try (PinariumSession s = session) {
            require(s.capabilities().contains("esp32-s3"), "Capabilities");
            require(s.clock().frequencyHz > 0, "Clock");
            require(s.snapshot().contains("کلید"), "UTF-8 snapshot");
            s.setParameter("کلید", "pressed", "true");
            require(s.snapshot().contains("\"pressed\":true"), "Configuration");
            require(s.takeEvents().contains("parameter"), "Event queue");
            require(s.takeUart().length == 0, "UART drain");
            require(s.audioSnapshot().pcm().length == 0, "PCM snapshot");
            expect(PinariumException.class, s::boot);
            expect(IllegalArgumentException.class, () -> s.run(0));
            AtomicReference<Throwable> failure = new AtomicReference<>();
            Thread other = new Thread(() -> {
                try { s.snapshot(); } catch (Throwable error) { failure.set(error); }
            });
            other.start(); other.join();
            require(failure.get() instanceof IllegalStateException, "Thread ownership");
        }
        session.close();
        expect(IllegalStateException.class, session::snapshot);
        System.out.println("Pinarium JNI smoke test passed");
    }
}
