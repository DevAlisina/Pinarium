package io.github.devalisina.pinarium.workbench;

import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.os.SystemClock;
import io.github.devalisina.pinarium.PinariumSession;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONObject;

/** Owns the native session exclusively on its simulation thread. */
final class SimulationWorker {
    static final class Source {
        final Uri uri;
        final String asset;
        Source(Uri uri, String asset) { this.uri = uri; this.asset = asset; }
        InputStream open(Context context) throws IOException {
            InputStream input = asset != null ? context.getAssets().open(asset)
                    : context.getContentResolver().openInputStream(uri);
            if (input == null) throw new IOException("Cannot open input");
            return input;
        }
    }
    static final class Image {
        final long offset;
        final Source source;
        Image(long offset, Source source) { this.offset = offset; this.source = source; }
    }
    interface Listener {
        void update(String mode, String snapshot, String info, String uart, String events, String message);
    }
    private static final long BUDGET = 25_000;
    private static final int TAIL = 16_384;
    private final Context context;
    private final Listener listener;
    private final HandlerThread thread = new HandlerThread("pinarium-simulation");
    private final Handler worker;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private PinariumSession session;
    private String mode = "idle";
    private final StringBuilder uart = new StringBuilder();
    private final StringBuilder events = new StringBuilder();
    private long lastReport, lastCycle;
    private volatile boolean closed;
    private String info = "";
    private final Runnable tick = this::tick;

    SimulationWorker(Context context, Listener listener) {
        this.context = context.getApplicationContext();
        this.listener = listener;
        thread.start();
        worker = new Handler(thread.getLooper());
    }
    private interface Action { void run() throws Exception; }
    private void submit(Action action) {
        if (closed) return;
        worker.post(() -> {
            if (closed) return;
            try { action.run(); }
            catch (Exception | LinkageError error) { fail(error); }
        });
    }
    private static byte[] read(Context context, Source source, int maximum) throws IOException {
        try (InputStream in = source.open(context); ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] buffer = new byte[16384];
            int n;
            while ((n = in.read(buffer)) != -1) {
                if (n > maximum - out.size()) throw new IOException("Input exceeds size limit");
                out.write(buffer, 0, n);
            }
            if (out.size() == 0) throw new IOException("Empty input file");
            return out.toByteArray();
        }
    }
    private void closeSession() {
        worker.removeCallbacks(tick);
        if (session != null) {
            session.close();
            session = null;
        }
        mode = "idle";
    }
    void start(String circuit, Source rom, List<Image> images) {
        submit(() -> {
            closeSession();
            uart.setLength(0);
            events.setLength(0);
            info = "";
            session = PinariumSession.create(circuit);
            JSONObject capabilities = new JSONObject(session.capabilities());
            long capacity = capabilities.getLong("flash_bytes");
            session.loadRom(read(context, rom, 32 * 1024 * 1024));
            List<long[]> ranges = new ArrayList<>();
            for (Image image : images) {
                if (image.offset < 0 || image.offset >= capacity) throw new IOException("Flash offset outside capacity");
                byte[] data = read(context, image.source, (int) (capacity - image.offset));
                long end = image.offset + data.length;
                for (long[] range : ranges) {
                    if (image.offset < range[1] && end > range[0]) throw new IOException("Overlapping flash images");
                }
                ranges.add(new long[] { image.offset, end });
                session.writeFlash(image.offset, data);
            }
            session.boot();
            mode = "running";
            lastReport = SystemClock.elapsedRealtime();
            lastCycle = session.clock().cycles;
            report("Firmware booted");
            worker.post(tick);
        });
    }
    void pause() { submit(() -> {
        if (!"running".equals(mode)) { report(""); return; }
        worker.removeCallbacks(tick);
        session.pause();
        mode = "paused";
        report("");
    }); }
    void resume() { submit(() -> {
        if (!"paused".equals(mode)) { report(""); return; }
        session.resume();
        mode = "running";
        lastReport = SystemClock.elapsedRealtime();
        lastCycle = session.clock().cycles;
        report("");
        worker.post(tick);
    }); }
    void reset() { submit(() -> {
        if (session == null) { report(""); return; }
        worker.removeCallbacks(tick);
        long cause = session.reset();
        mode = "running";
        lastReport = SystemClock.elapsedRealtime();
        lastCycle = session.clock().cycles;
        report("Reset cause: " + cause);
        worker.post(tick);
    }); }
    void stop() { submit(() -> {
        closeSession();
        info = "";
        report("Session closed");
    }); }
    void setParameter(String id, String key, String value) {
        submit(() -> {
            if (session != null) {
                try { session.setParameter(id, key, value); }
                catch (RuntimeException error) { report(error.getMessage()); return; }
            }
            report("Parameter updated");
        });
    }
    void send(String value) {
        submit(() -> {
            if (session == null) { report(""); return; }
            byte[] bytes = value.getBytes(StandardCharsets.UTF_8);
            int n;
            try { n = session.sendUart(0, bytes); }
            catch (RuntimeException error) { report(error.getMessage()); return; }
            report("UART0 accepted " + n + "/" + bytes.length + " bytes");
        });
    }
    private void tick() {
        if (closed || !"running".equals(mode)) return;
        try {
            PinariumSession.RunResult result = session.run(BUDGET);
            if (result != PinariumSession.RunResult.BUDGET_REACHED) {
                mode = result == PinariumSession.RunResult.HALTED ? "halted" : "reset-requested";
                report(result.name());
                return;
            }
            if (SystemClock.elapsedRealtime() - lastReport >= 400) report("");
            worker.postDelayed(tick, 1);
        } catch (Exception | LinkageError error) { fail(error); }
    }
    private static void appendTail(StringBuilder buffer, String text) {
        buffer.append(text);
        if (buffer.length() > TAIL) buffer.delete(0, buffer.length() - TAIL);
    }
    private void report(String message) throws Exception {
        String snapshot = "";
        if (session != null) {
            appendTail(uart, new String(session.takeUart(), StandardCharsets.UTF_8));
            JSONObject batch = new JSONObject(session.takeEvents());
            if (batch.optInt("dropped") > 0) appendTail(events, "Dropped " + batch.optInt("dropped") + " events\n");
            org.json.JSONArray list = batch.optJSONArray("events");
            if (list != null) for (int i = 0; i < list.length(); i++) appendTail(events, list.get(i).toString() + "\n");
            PinariumSession.Clock clock = session.clock();
            long now = SystemClock.elapsedRealtime();
            double speed = clock.frequencyHz > 0 && now > lastReport && "running".equals(mode)
                    ? (clock.cycles - lastCycle) * 1000.0 / clock.frequencyHz / (now - lastReport) : 0;
            info = String.format(java.util.Locale.ROOT, "%.3f s virtual · %.2fx real time · %d cycles",
                    clock.cycles / (double) clock.frequencyHz, speed, clock.cycles);
            lastCycle = clock.cycles;
            lastReport = now;
            snapshot = new JSONObject(session.snapshot()).toString(2);
        }
        publish(snapshot, message);
    }
    private void publish(String snapshot, String message) {
        String state = mode, details = info, serial = uart.toString(), log = events.toString();
        ui.post(() -> { if (!closed) listener.update(state, snapshot, details, serial, log, message == null ? "" : message); });
    }
    private void fail(Throwable error) {
        closeSession();
        info = "";
        publish("", error.getMessage() == null ? error.toString() : error.getMessage());
    }
    void close() {
        closed = true;
        worker.removeCallbacksAndMessages(null);
        worker.post(() -> { closeSession(); thread.quitSafely(); });
    }
}
