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
            require(s.debug("{\"op\":\"trace-start\",\"capacity\":16}").contains("true"), "Trace start");
            s.setParameter("کلید","pressed","false");
            require(s.debug("{\"op\":\"trace-read\"}").contains("\"level\":\"low\""), "Trace transition");
            require(s.debug("{\"op\":\"trace-vcd\"}").contains("$enddefinitions"), "VCD");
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
        for (String board : new String[] {"esp32", "esp32-s3", "esp32-c3", "esp32-c6"}) {
            try (PinariumSession s = PinariumSession.create(
                    "{\"board\":\"" + board + "\",\"components\":[],\"connections\":[]}")) {
                require(s.snapshot().contains("\"board\":\"" + board + "\""), "Selected backend " + board);
                long hz = board.equals("esp32") || board.equals("esp32-s3") ? 240_000_000L : 160_000_000L;
                require(s.clock().frequencyHz == hz, "Reference clock " + board);
            }
        }
        String hostCircuit="{\"board\":\"esp32-s3\",\"components\":[{\"id\":\"b\",\"model\":{\"type\":\"button\"}},{\"id\":\"gate\",\"model\":{\"type\":\"host-inverter\"}},{\"id\":\"led\",\"model\":{\"type\":\"led\"}}],\"connections\":[[\"b.OUT\",\"gate.I0\"],[\"gate.O0\",\"led.IN\"]]}";
        String definitions="[{\"name\":\"host-inverter\",\"inputs\":1,\"outputs\":1}]";
        try(PinariumSession s=PinariumSession.create(hostCircuit,definitions,request->{
            if(request.contains("\"event\":\"signal\""))return "{\"state\":{},\"drives\":[{\"pin\":\"O0\",\"drive\":\""+(request.contains("\"level\":\"high\"")?"low":"high")+"\"}]}";
            return "{\"state\":{}}";
        })){
            require(s.snapshot().contains("\"on\":true"),"Host callback initial signal");
            s.setParameter("b","pressed","true");
            require(s.snapshot().contains("\"on\":false"),"Host callback transition");
            require(s.capabilities().contains("host-inverter"),"Host model descriptor");
        }
        System.out.println("Pinarium JNI smoke test passed");
    }
}
