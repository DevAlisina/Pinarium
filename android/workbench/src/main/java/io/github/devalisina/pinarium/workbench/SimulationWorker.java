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
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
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
    private long budget = 25_000;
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
    private short[] pcmInput;
    private int pcmOffset, pcmPort;
    interface Result<T> { void accept(T value, String error); }
    private <T> void deliver(Result<T> callback,T value,String error) {
        ui.post(() -> { if (!closed) callback.accept(value,error); });
    }
    private interface Query<T> { T run() throws Exception; }
    private <T> void query(Query<T> operation,Result<T> callback) {
        if (closed) return;
        worker.post(() -> {
            if (closed) return;
            try { deliver(callback,operation.run(),null); }
            catch (Exception | LinkageError error) { deliver(callback,null,error.getMessage()==null?error.toString():error.getMessage()); }
        });
    }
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
        pcmInput=null; pcmOffset=0;
        mode = "idle";
    }
    void inspect(String circuit, boolean useDraft, Result<String> callback) {
        query(() -> {
            if (!useDraft && session!=null) return session.capabilities();
            try(PinariumSession probe=PinariumSession.create(circuit)) { return probe.capabilities(); }
        },callback);
    }
    void setBudget(long value) { submit(() -> { if(value<1 || value>250000) throw new IllegalArgumentException("Budget must be 1–250000"); budget=value; }); }
    void start(String circuit, Source rom, List<Image> images,String wifi,Source bleElf,boolean fullBle) {
        submit(() -> {
            closeSession();
            uart.setLength(0);
            events.setLength(0);
            info = "";
            session = PinariumSession.create(circuit);
            JSONObject capabilities = new JSONObject(session.capabilities());
            long capacity = capabilities.getLong("flash_bytes");
            boolean romRequired=capabilities.optBoolean("rom_required",true);
            if(romRequired)session.loadRom(read(context, rom, 32 * 1024 * 1024));
            if(!romRequired && (images.size()!=1 || images.get(0).offset!=0))
                throw new IOException("AVR requires one firmware image at offset 0");
            List<long[]> ranges = new ArrayList<>();
            for (Image image : images) {
                if (image.offset < 0 || image.offset >= capacity) throw new IOException("Flash offset outside capacity");
                byte[] data = read(context, image.source, romRequired?(int)(capacity-image.offset):1024*1024);
                long end = image.offset + data.length;
                for (long[] range : ranges) {
                    if (image.offset < range[1] && end > range[0]) throw new IOException("Overlapping flash images");
                }
                ranges.add(new long[] { image.offset, end });
                session.writeFlash(image.offset, data);
            }
            if(wifi!=null)session.network(wifi);
            if(bleElf!=null)session.network("{\"op\":\"ble-enable\"}",read(context,bleElf,32*1024*1024));
            else if(fullBle)session.network("{\"op\":\"ble-enable\",\"full_controller\":true}");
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
        if(session==null){report("");return;}
        worker.removeCallbacks(tick);
        session.stop(); mode="stopped";
        report("Guest stopped; Reset to restart or Close to edit circuit");
    }); }
    void closeGuest() { submit(() -> { closeSession(); info=""; report("Session closed"); }); }
    void step(long steps) { submit(() -> {
        if(!"paused".equals(mode)){report("Pause before stepping");return;}
        session.resume();
        pumpPcm();
        PinariumSession.RunResult result=session.run(steps);
        if(result==PinariumSession.RunResult.BUDGET_REACHED){session.pause();mode="paused";}
        else mode=result==PinariumSession.RunResult.DEBUG_PAUSED?"paused":result==PinariumSession.RunResult.HALTED?"halted":"reset-requested";
        report("Step result: "+result.name());
    }); }
    void clearLogs(){submit(()->{uart.setLength(0);events.setLength(0);report("");});}
    void setParameter(String id, String key, String value) {
        submit(() -> {
            if (session != null) {
                try { session.setParameter(id, key, value); }
                catch (RuntimeException error) { report(error.getMessage()); return; }
            }
            report("Parameter updated");
        });
    }
    void send(int port, byte[] bytes) {
        submit(() -> {
            if (session == null) { report(""); return; }
            int n;
            try { n = session.sendUart(port, bytes); }
            catch (RuntimeException error) { report(error.getMessage()); return; }
            report("UART"+port+" accepted " + n + "/" + bytes.length + " bytes");
        });
    }
    void queuePcm(int port, Uri uri, Result<String> callback) {
        query(() -> {
            if(session==null)throw new IllegalStateException("Start a session first");
            org.json.JSONArray ports=new JSONObject(session.capabilities()).getJSONArray("i2s_ports");
            boolean valid=false;for(int i=0;i<ports.length();i++)if(ports.getInt(i)==port)valid=true;
            if(!valid)throw new IllegalArgumentException("Unsupported I2S port");
            byte[] bytes=read(context,new Source(uri,null),4*1024*1024);
            if(bytes.length%4!=0)throw new IOException("Stereo PCM must contain complete 4-byte frames");
            short[] samples=new short[bytes.length/2];
            ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer().get(samples);
            pcmInput=samples;pcmOffset=0;pcmPort=port;
            pumpPcm();
            return "PCM queued; remaining frames: "+remainingPcm();
        },callback);
    }
    void cancelPcm(){submit(()->{pcmInput=null;pcmOffset=0;report("Pending host PCM cleared");});}
    private int remainingPcm(){return pcmInput==null?0:(pcmInput.length-pcmOffset)/2;}
    private void pumpPcm(){
        if(pcmInput==null)return;
        int n=Math.min(4096,pcmInput.length-pcmOffset);
        if(n==0){pcmInput=null;pcmOffset=0;return;}
        short[] chunk=java.util.Arrays.copyOfRange(pcmInput,pcmOffset,pcmOffset+n);
        int accepted=session.pushPcm(pcmPort,chunk);
        pcmOffset+=accepted*2;
        if(pcmOffset==pcmInput.length){pcmInput=null;pcmOffset=0;}
    }
    void network(String request,Result<String> callback){query(()->{if(session==null)throw new IllegalStateException("Start a session first");return session.network(request);},callback);}
    void debug(String request,Result<String> callback){query(()->{if(session==null)throw new IllegalStateException("Start a session first");return session.debug(request);},callback);}
    void audio(Result<PinariumSession.AudioSnapshot> callback){
        query(()->{if(session==null)throw new IllegalStateException("Start a session first");return session.audioSnapshot();},callback);
    }
    void saveAudio(Uri uri, PinariumSession.AudioSnapshot capture, Result<String> callback){
        query(()->{
            byte[] bytes=capture.pcm();
            if(capture.sampleRate<=0||bytes.length==0)throw new IOException("No captured PCM");
            try(OutputStream out=context.getContentResolver().openOutputStream(uri,"wt")){
                if(out==null)throw new IOException("Cannot open output");
                writeWav(out,bytes,capture.sampleRate);
            }
            return "Captured PCM saved as WAV";
        },callback);
    }
    static void writeWav(OutputStream out,byte[] bytes,int rate)throws IOException{
        ByteBuffer header=ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN);
        header.put(new byte[]{'R','I','F','F'}).putInt(36+bytes.length)
              .put(new byte[]{'W','A','V','E','f','m','t',' '}).putInt(16)
              .putShort((short)1).putShort((short)1).putInt(rate).putInt(rate*2)
              .putShort((short)2).putShort((short)16).put(new byte[]{'d','a','t','a'}).putInt(bytes.length);
        out.write(header.array());out.write(bytes);
    }
    private void tick() {
        if (closed || !"running".equals(mode)) return;
        try {
            pumpPcm();
            PinariumSession.RunResult result = session.run(budget);
            if (result != PinariumSession.RunResult.BUDGET_REACHED) {
                mode = result == PinariumSession.RunResult.DEBUG_PAUSED ? "paused" : result == PinariumSession.RunResult.HALTED ? "halted" : "reset-requested";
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
            if(remainingPcm()>0)info+=" · PCM pending "+remainingPcm();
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
