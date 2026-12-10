package io.github.devalisina.pinarium.workbench;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.res.Configuration;
import android.database.Cursor;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONObject;

public final class MainActivity extends Activity {
    private static final String[] BOARDS = {"esp32-s3", "esp32", "esp32-c3", "esp32-c6"};
    private static final int PICK_ROM = 10, PICK_IMAGE = 11, OPEN_JSON = 12, SAVE_JSON = 13;
    private static final String INITIAL = "{\n  \"board\": \"esp32-s3\",\n  \"components\": [],\n  \"connections\": []\n}";
    private final List<FlashRow> images = new ArrayList<>();
    private SimulationWorker worker;
    private EditText editor;
    private LinearLayout setup, circuit, monitor, imageList;
    private TextView status, clock, romLabel, output;
    private Button run, pause, reset, stop, demo, parameter, send, addImage, romButton;
    private Spinner chip, monitorType;
    private SimulationWorker.Source rom;
    private FlashRow pendingImage;
    private boolean busy, changingChip;
    private String mode = "idle", snapshot = "", serial = "", events = "";
    private int tab;

    private int dp(int value) { return (int) (value * getResources().getDisplayMetrics().density + 0.5f); }
    private LinearLayout vertical() {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }
    private LinearLayout horizontal() {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.HORIZONTAL);
        l.setGravity(Gravity.CENTER_VERTICAL);
        return l;
    }
    private TextView label(String text) {
        TextView t = new TextView(this);
        t.setText(text); t.setTextSize(14);
        t.setPadding(dp(4), dp(6), dp(4), dp(6));
        return t;
    }
    private Button button(String text, View.OnClickListener click) {
        Button b = new Button(this);
        b.setText(text); b.setAllCaps(false);
        b.setOnClickListener(click);
        return b;
    }
    private void equal(LinearLayout row, View view) {
        row.addView(view, new LinearLayout.LayoutParams(0, -2, 1));
    }
    private EditText field(String hint, String value, boolean multiline) {
        EditText e = new EditText(this);
        e.setHint(hint); e.setText(value);
        e.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                | (multiline ? InputType.TYPE_TEXT_FLAG_MULTI_LINE : 0));
        e.setSingleLine(!multiline);
        return e;
    }
    private ScrollView scroll(View content) {
        ScrollView s = new ScrollView(this); s.setFillViewport(true); s.addView(content); return s;
    }
    private Spinner spinner(String[] values) {
        Spinner s = new Spinner(this);
        ArrayAdapter<String> a = new ArrayAdapter<>(this, android.R.layout.simple_spinner_item, values);
        a.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        s.setAdapter(a); return s;
    }
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        worker = new SimulationWorker(this, this::updated);
        LinearLayout root = vertical();
        root.setPadding(dp(8), dp(4), dp(8), dp(4));
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            if (Build.VERSION.SDK_INT >= 35) {
                android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                v.setPadding(dp(8) + bars.left, dp(4) + bars.top, dp(8) + bars.right, dp(4) + bars.bottom);
            } else {
                v.setPadding(dp(8), dp(4), dp(8), dp(4));
            }
            return insets;
        });
        // On Android versions enforcing edge-to-edge, consume system bar insets in the root layout.
        TextView title = label("Pinarium Workbench");
        title.setTextSize(20); title.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        root.addView(title);
        LinearLayout controls = horizontal();
        run = button("Run", v -> start());
        pause = button("Pause", v -> { if ("paused".equals(mode)) worker.resume(); else worker.pause(); });
        reset = button("Reset", v -> worker.reset());
        stop = button("Stop", v -> worker.stop());
        equal(controls, run); equal(controls, pause); equal(controls, reset); equal(controls, stop);
        root.addView(controls);
        status = label("Ready");
        status.setTextIsSelectable(true);
        root.addView(status);
        clock = label("");
        root.addView(clock);
        LinearLayout tabs = horizontal();
        equal(tabs, button("Firmware", v -> show(0)));
        equal(tabs, button("Circuit", v -> show(1)));
        equal(tabs, button("Monitor", v -> show(2)));
        root.addView(tabs);
        FrameLayout body = new FrameLayout(this);
        root.addView(body, new LinearLayout.LayoutParams(-1, 0, 1));
        setup = vertical(); circuit = vertical(); monitor = vertical();
        body.addView(setup, new FrameLayout.LayoutParams(-1,-1));
        body.addView(circuit, new FrameLayout.LayoutParams(-1,-1));
        body.addView(monitor, new FrameLayout.LayoutParams(-1,-1));
        buildCircuit(); buildSetup(); buildMonitor();
        setContentView(root);
        restoreDraft();
        show(0); refreshControls();
    }
    private void buildCircuit() {
        LinearLayout bar = horizontal();
        equal(bar, button("Open JSON", v -> pick(OPEN_JSON, "application/json")));
        equal(bar, button("Save JSON", v -> saveDocument()));
        equal(bar, button("Format", v -> {
            if (busy || !"idle".equals(mode)) return;
            try { editor.setText(new JSONObject(editor.getText().toString()).toString(2)); }
            catch (Exception e) { notice(e.getMessage()); }
        }));
        circuit.addView(bar);
        editor = field("Circuit JSON", INITIAL, true);
        editor.setTypeface(Typeface.MONOSPACE); editor.setTextSize(14);
        editor.setGravity(Gravity.TOP | Gravity.START);
        editor.setHorizontallyScrolling(false);
        circuit.addView(editor, new LinearLayout.LayoutParams(-1,0,1));
    }
    private void buildSetup() {
        LinearLayout content = vertical();
        content.addView(label("Microcontroller"));
        chip = spinner(BOARDS);
        content.addView(chip);
        chip.setOnItemSelectedListener(new android.widget.AdapterView.OnItemSelectedListener() {
            public void onNothingSelected(android.widget.AdapterView<?> parent) {}
            public void onItemSelected(android.widget.AdapterView<?> parent, View view, int pos, long id) {
                if (changingChip || editor == null) return;
                try {
                    JSONObject c = new JSONObject(editor.getText().toString());
                    if (!BOARDS[pos].equals(c.optString("board"))) {
                        c.put("board", BOARDS[pos]); editor.setText(c.toString(2));
                        if (!images.isEmpty() && images.get(0).source == null)
                            images.get(0).offset.setText(pos == 1 ? "0x1000" : "0x0");
                    }
                } catch (Exception ignored) { }
            }
        });
        demo = button("Load built-in ESP32-S3 demo", v -> loadDemo());
        content.addView(demo);
        try (InputStream ignored = getAssets().open("demo/rom.elf")) {}
        catch (IOException e) { demo.setVisibility(View.GONE); }
        romButton = button("Choose ROM ELF", v -> pick(PICK_ROM, "*/*"));
        content.addView(romButton);
        romLabel = label("No ROM selected"); content.addView(romLabel);
        content.addView(label("Flash images — hexadecimal or decimal offsets"));
        imageList = vertical(); content.addView(imageList);
        addImage = button("Add flash image", v -> addRow("0x0", null, null));
        content.addView(addImage);
        addRow("0x0", null, null); addRow("0x8000", null, null); addRow("0x10000", null, null);
        content.addView(label("Use the offsets generated by your firmware build. Empty rows are ignored."));
        Button about = button("About / notices", v -> new AlertDialog.Builder(this)
                .setTitle("Pinarium Workbench").setMessage("Native ESP32 simulation using Pinarium.\n\nDemo ROM: © 2015–2022 Espressif Systems (Shanghai) Co. Ltd., Apache-2.0.\nDemo firmware: Pinarium examples, built with ESP-IDF.\n\nSources and notices: github.com/DevAlisina/Pinarium")
                .setPositiveButton("OK", null).show());
        content.addView(about);
        setup.addView(scroll(content), new LinearLayout.LayoutParams(-1,-1));
    }
    private void buildMonitor() {
        monitorType = spinner(new String[]{"Components / state", "UART0", "Events"});
        monitor.addView(monitorType);
        monitorType.setOnItemSelectedListener(new android.widget.AdapterView.OnItemSelectedListener() {
            public void onNothingSelected(android.widget.AdapterView<?> parent) {}
            public void onItemSelected(android.widget.AdapterView<?> parent, View view, int pos, long id) { renderMonitor(); }
        });
        LinearLayout actions = horizontal();
        parameter = button("Set parameter", v -> parameterDialog());
        send = button("Send UART", v -> {
            EditText value = field("UART0 text", "", true);
            new AlertDialog.Builder(this).setTitle("Send UART0").setView(value)
                    .setPositiveButton("Send", (d,w) -> worker.send(value.getText().toString())).setNegativeButton("Cancel",null).show();
        });
        equal(actions, parameter); equal(actions, send); monitor.addView(actions);
        output = label(""); output.setTypeface(Typeface.MONOSPACE);
        output.setTextSize(12); output.setTextIsSelectable(true);
        monitor.addView(scroll(output), new LinearLayout.LayoutParams(-1,0,1));
    }
    private final class FlashRow {
        LinearLayout view;
        EditText offset;
        Button choose, remove;
        SimulationWorker.Source source;
        String name;
    }
    private void addRow(String offset, SimulationWorker.Source source, String name) {
        if (images.size() >= 16) { notice("At most 16 flash images"); return; }
        FlashRow r = new FlashRow(); r.view = horizontal();
        r.offset = field("Offset",offset,false); r.offset.setTypeface(Typeface.MONOSPACE);
        r.source = source; r.name = name;
        r.choose = button(name == null ? "Choose BIN" : name, v -> { pendingImage = r; pick(PICK_IMAGE,"*/*"); });
        r.choose.setSingleLine(true); r.choose.setEllipsize(android.text.TextUtils.TruncateAt.END);
        r.remove = button("×", v -> { images.remove(r); imageList.removeView(r.view); });
        r.remove.setContentDescription("Remove flash image");
        r.view.addView(r.offset,new LinearLayout.LayoutParams(dp(100),-2));
        r.view.addView(r.choose,new LinearLayout.LayoutParams(0,-2,1));
        r.view.addView(r.remove,new LinearLayout.LayoutParams(dp(48),-2));
        images.add(r); imageList.addView(r.view);
    }
    private void show(int selected) {
        tab = selected;
        setup.setVisibility(selected == 0 ? View.VISIBLE : View.GONE);
        circuit.setVisibility(selected == 1 ? View.VISIBLE : View.GONE);
        monitor.setVisibility(selected == 2 ? View.VISIBLE : View.GONE);
        if (selected == 0) syncChip();
        if (selected == 2) renderMonitor();
    }
    private void syncChip() {
        try {
            String board = new JSONObject(editor.getText().toString()).getString("board");
            for (int i=0;i<BOARDS.length;i++) if (BOARDS[i].equals(board)) {
                if (chip.getSelectedItemPosition() != i) {
                    changingChip = true; chip.setSelection(i); changingChip = false;
                }
                break;
            }
        } catch (Exception ignored) {}
    }
    private void loadDemo() {
        if (busy || !"idle".equals(mode)) return;
        try {
            editor.setText(readText(getAssets().open("demo/circuit.json")));
            rom = new SimulationWorker.Source(null,"demo/rom.elf");
            romLabel.setText("Built-in S3 ROM");
            images.clear(); imageList.removeAllViews();
            addRow("0x0",new SimulationWorker.Source(null,"demo/bootloader.bin"),"Bootloader");
            addRow("0x8000",new SimulationWorker.Source(null,"demo/partition-table.bin"),"Partitions");
            addRow("0x10000",new SimulationWorker.Source(null,"demo/app.bin"),"Application");
            syncChip(); notice("Demo ready — press Run");
        } catch (IOException e) { notice(e.getMessage()); }
    }
    private static long offset(String value) {
        value = value.trim();
        long number = value.startsWith("0x") || value.startsWith("0X")
                ? Long.parseLong(value.substring(2),16) : Long.parseLong(value);
        if (number < 0) throw new IllegalArgumentException("Negative flash offset");
        return number;
    }
    private void start() {
        if (busy || !"idle".equals(mode)) return;
        try {
            JSONObject c = new JSONObject(editor.getText().toString());
            if (rom == null) throw new IllegalArgumentException("Choose a ROM ELF or load the demo");
            List<SimulationWorker.Image> selected = new ArrayList<>();
            for (FlashRow row : images) if (row.source != null)
                selected.add(new SimulationWorker.Image(offset(row.offset.getText().toString()),row.source));
            if (selected.isEmpty()) throw new IllegalArgumentException("Choose at least one flash image");
            busy = true; status.setText("Loading firmware…"); refreshControls(); show(2);
            worker.start(c.toString(),rom,selected);
        } catch (Exception e) { notice(e.getMessage()); }
    }
    private void updated(String mode, String snapshot, String info, String uart, String events, String message) {
        this.mode = mode; busy = false;
        this.snapshot = snapshot; this.serial = uart; this.events = events;
        status.setText(mode + (message.isEmpty() ? "" : " · " + message));
        clock.setText(info);
        refreshControls();
        if (tab == 2) renderMonitor();
    }
    private void refreshControls() {
        boolean idle = !busy && "idle".equals(mode);
        boolean running = "running".equals(mode), paused = "paused".equals(mode);
        run.setEnabled(idle); pause.setEnabled(!busy && (running || paused));
        pause.setText(paused ? "Resume" : "Pause");
        reset.setEnabled(!busy && !idle); stop.setEnabled(!busy && !idle);
        demo.setEnabled(idle); chip.setEnabled(idle); romButton.setEnabled(idle); addImage.setEnabled(idle);
        editor.setEnabled(idle);
        for (FlashRow row : images) { row.offset.setEnabled(idle); row.choose.setEnabled(idle); row.remove.setEnabled(idle); }
        parameter.setEnabled(!busy && !idle); send.setEnabled(!busy && (running || paused));
    }
    private void renderMonitor() {
        if (output == null || monitorType == null) return;
        String text = monitorType.getSelectedItemPosition() == 1 ? serial : monitorType.getSelectedItemPosition() == 2 ? events : snapshot;
        if (!text.contentEquals(output.getText())) output.setText(text);
    }
    private void parameterDialog() {
        LinearLayout form = vertical(); form.setPadding(dp(16),0,dp(16),0);
        EditText id = field("Component ID (e.g. sensor)","",false);
        EditText key = field("Parameter (e.g. distance_cm)","",false);
        EditText value = field("JSON value (e.g. 50)","",false);
        form.addView(id); form.addView(key); form.addView(value);
        new AlertDialog.Builder(this).setTitle("Set component parameter").setView(form)
                .setPositiveButton("Apply",(d,w)->worker.setParameter(id.getText().toString(),key.getText().toString(),value.getText().toString()))
                .setNegativeButton("Cancel",null).show();
    }
    private void notice(String message) { status.setText(message == null ? "Operation failed" : message); }
    private void pick(int code,String type) {
        if (busy || !"idle".equals(mode)) { notice("Stop the session before changing input files"); return; }
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE); i.setType(type);
        if (code == OPEN_JSON) i.setType("*/*");
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
        try { startActivityForResult(i,code); } catch (Exception e) { notice(e.getMessage()); }
    }
    private void saveDocument() {
        Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE); i.setType("application/json");
        i.putExtra(Intent.EXTRA_TITLE,"circuit.json");
        try { startActivityForResult(i,SAVE_JSON); } catch (Exception e) { notice(e.getMessage()); }
    }
    private String filename(Uri uri) {
        try (Cursor c = getContentResolver().query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)) {
            if (c != null && c.moveToFirst()) return c.getString(0);
        } catch (Exception ignored) {}
        return "Selected file";
    }
    private static String readText(InputStream input) throws IOException {
        if (input == null) throw new IOException("Cannot open document");
        try (InputStream in = input; ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] b = new byte[4096]; int n;
            while ((n=in.read(b))!=-1) {
                if (out.size()+n>512*1024) throw new IOException("Circuit exceeds 512 KiB");
                out.write(b,0,n);
            }
            return new String(out.toByteArray(),StandardCharsets.UTF_8);
        }
    }
    @Override protected void onActivityResult(int request,int result,Intent data) {
        super.onActivityResult(request,result,data);
        if (result != RESULT_OK || data == null || data.getData() == null) { pendingImage=null; return; }
        Uri uri = data.getData();
        try {
            if (request == SAVE_JSON) {
                final byte[] bytes=editor.getText().toString().getBytes(StandardCharsets.UTF_8);
                new Thread(() -> {
                    try (OutputStream out=getContentResolver().openOutputStream(uri,"wt")) {
                        if(out==null)throw new IOException("Cannot open output"); out.write(bytes);
                        runOnUiThread(()->notice("Circuit saved"));
                    } catch(Exception e){runOnUiThread(()->notice(e.getMessage()));}
                },"pinarium-save").start();
                return;
            }
            if (request == OPEN_JSON) {
                new Thread(()->{
                    try {
                        String text=readText(getContentResolver().openInputStream(uri));
                        new JSONObject(text);
                        runOnUiThread(()->{if(!isDestroyed()&&"idle".equals(mode)){editor.setText(text);syncChip();notice("Circuit opened");}});
                    } catch(Exception e){runOnUiThread(()->notice(e.getMessage()));}
                },"pinarium-open").start();
                return;
            }
            try { getContentResolver().takePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION); }
            catch (SecurityException ignored) {}
            if (request == PICK_ROM) { rom=new SimulationWorker.Source(uri,null); romLabel.setText(filename(uri)); }
            else if (request == PICK_IMAGE && pendingImage != null && images.contains(pendingImage)) {
                pendingImage.source=new SimulationWorker.Source(uri,null); pendingImage.name=filename(uri);
                pendingImage.choose.setText(pendingImage.name);
            }
        } catch(Exception e){notice(e.getMessage());}
        finally {pendingImage=null;}
    }
    private void restoreDraft() {
        editor.setText(getPreferences(MODE_PRIVATE).getString("circuit",INITIAL));
        syncChip();
    }
    @Override protected void onStop() {
        super.onStop();
        getPreferences(MODE_PRIVATE).edit().putString("circuit",editor.getText().toString()).apply();
        if ("running".equals(mode) || busy) worker.pause();
    }
    @Override public void onConfigurationChanged(Configuration config) { super.onConfigurationChanged(config); }
    @Override protected void onDestroy() {
        worker.close(); super.onDestroy();
    }
}
