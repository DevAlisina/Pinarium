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
import org.json.JSONArray;
import org.json.JSONException;
import io.github.devalisina.pinarium.PinariumSession;
import java.util.Arrays;

public final class MainActivity extends Activity {
    private String[] boards = {"esp32-s3", "esp32", "esp32-c3", "esp32-c6"};
    private static final int PICK_ROM = 10, PICK_IMAGE = 11, OPEN_JSON = 12, SAVE_JSON = 13, PICK_PCM = 14, SAVE_WAV = 15, SAVE_VCD = 16, PICK_BLE_ELF = 17;
    private static final String INITIAL = "{\n  \"board\": \"esp32-s3\",\n  \"components\": [],\n  \"connections\": []\n}";
    private final List<FlashRow> images = new ArrayList<>();
    private SimulationWorker worker;
    private EditText editor;
    private SchematicEditor schematic;
    private SignalPlot plot;
    private LinearLayout plotPane;
    private Button rawToggle;
    private boolean rawCircuit,schematicPending;
    private JSONObject draftCaps;
    private String draftCapsKey="";
    private LinearLayout setup, circuit, monitor, imageList;
    private TextView status, clock, romLabel, output;
    private Button run, pause, reset, stop, demo, parameter, send, addImage, romButton;
    private Spinner chip, monitorType;
    private SimulationWorker.Source rom;
    private FlashRow pendingImage;
    private boolean busy, changingChip;
    private String mode = "idle", snapshot = "", serial = "", events = "";
    private int tab;
    private Button step, closeGuest, audio, deviceEdit, validate, capabilitiesButton;
    private Spinner deviceSelect;
    private LinearLayout devicePane;
    private DevicePreview preview;
    private TextView deviceState;
    private String[] deviceIds=new String[0];
    private JSONObject activeCircuit;
    private JSONObject activeCaps;
    private boolean capsPending;
    private int pcmPort;
    private PinariumSession.AudioSnapshot capture;
    private android.media.MediaPlayer player;
    private String vcdExport="";
    private Button debugButton,radioSetup,radioMonitor;
    private String wifiConfig;
    private SimulationWorker.Source bleElf;
    private boolean fullBle;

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
        try (PinariumSession probe=PinariumSession.create(INITIAL)) {
            JSONArray supported=new JSONObject(probe.capabilities()).getJSONArray("supported_boards");
            List<String> available=new ArrayList<>();
            for(String board:boards)available.add(board);
            for(int i=0;i<supported.length();i++){
                String board=supported.getString(i);
                if(!available.contains(board))available.add(board);
            }
            boards=available.toArray(new String[0]);
        } catch(Exception ignored) { }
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
        LinearLayout advanced=horizontal();
        step=button("Step",v->stepDialog());
        closeGuest=button("Close",v->worker.closeGuest());
        equal(advanced,step);equal(advanced,closeGuest);equal(advanced,button("Budget",v->budgetDialog()));
        root.addView(advanced);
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
            try { editor.setText(new JSONObject(editor.getText().toString()).toString(2)); refreshSchematic(); }
            catch (Exception e) { notice(e.getMessage()); }
        }));
        circuit.addView(bar);
        LinearLayout tools=horizontal();
        deviceEdit=button("Devices",v->editDevices());
        validate=button("Validate",v->validateDraft());
        equal(tools,deviceEdit);equal(tools,validate);
        circuit.addView(tools);
        editor = field("Circuit JSON", INITIAL, true);
        editor.setTypeface(Typeface.MONOSPACE); editor.setTextSize(14);
        editor.setGravity(Gravity.TOP | Gravity.START);
        editor.setHorizontallyScrolling(false);
        rawToggle=button("JSON",v->{rawCircuit=!rawCircuit;updateCircuitView();});
        equal(tools,rawToggle);
        circuit.addView(editor, new LinearLayout.LayoutParams(-1,0,1));
        schematic=new SchematicEditor(this,new SchematicEditor.Host(){
            public void changed(JSONObject doc){if(!busy&&"idle".equals(mode)){editor.setText(pretty(doc));notice("Circuit updated");}}
            public void addDevice(){schematicDevice(null);}
            public void editDevice(String id){schematicDevice(id);}
            public void message(String text){notice(text);}
        });
        circuit.addView(schematic,new LinearLayout.LayoutParams(-1,0,1));
        editor.setVisibility(View.GONE);
    }
    private void updateCircuitView(){
        editor.setVisibility(rawCircuit?View.VISIBLE:View.GONE);schematic.setVisibility(rawCircuit?View.GONE:View.VISIBLE);
        rawToggle.setText(rawCircuit?"Schematic":"JSON");if(!rawCircuit)refreshSchematic();
    }
    private JSONObject snapshotObject(){try{return new JSONObject(snapshot);}catch(Exception e){return new JSONObject();}}
    private void refreshSchematic(){
        if(rawCircuit||schematic==null||tab!=1)return;
        try{
            boolean idle=!busy&&"idle".equals(mode);
            JSONObject doc=idle?draft():activeCircuit;
            if(doc==null)return;
            if(!idle){schematic.document(doc,activeCaps,snapshotObject(),false);return;}
            String key=doc.optString("board")+"|"+String.valueOf(doc.optJSONArray("models"));
            if(key.equals(draftCapsKey)&&draftCaps!=null){Catalog.load(draftCaps);schematic.document(doc,draftCaps,new JSONObject(),true);return;}
            schematic.document(doc,new JSONObject(),new JSONObject(),true);
            if(schematicPending)return;
            JSONObject empty=new JSONObject().put("board",doc.getString("board")).put("components",new JSONArray()).put("connections",new JSONArray()).put("models",Schematic.array(doc,"models"));
            schematicPending=true;
            worker.inspect(empty.toString(),true,(value,error)->{
                schematicPending=false;if(error!=null){notice(error);return;}
                try{draftCaps=new JSONObject(value);draftCapsKey=key;Catalog.load(draftCaps);refreshSchematic();}catch(Exception e){notice(e.getMessage());}
            });
        }catch(Exception e){notice(e.getMessage());}
    }
    private void schematicDevice(String id){
        if(busy||!"idle".equals(mode))return;
        if(draftCaps==null||schematicPending){notice("Select a supported board and open the schematic");return;}
        try{
            JSONObject c=draft();Catalog.load(draftCaps);
            if(id==null){String[] names=Catalog.names(draftCaps);new AlertDialog.Builder(this).setTitle("Choose model").setItems(names,(dlg,i)->deviceForm(c,draftCaps,names[i],null)).show();}
            else for(JSONObject item:Catalog.devices(c))if(id.equals(item.optString("id"))){deviceForm(c,draftCaps,Catalog.type(item),item);return;}
        }catch(Exception e){notice(e.getMessage());}
    }
    private void buildSetup() {
        LinearLayout content = vertical();
        content.addView(label("Microcontroller"));
        chip = spinner(boards);
        content.addView(chip);
        capabilitiesButton=button("Chip capabilities",v->inspectCapabilities());
        content.addView(capabilitiesButton);
        radioSetup=button("Virtual radio setup",v->radioSetupDialog());content.addView(radioSetup);
        chip.setOnItemSelectedListener(new android.widget.AdapterView.OnItemSelectedListener() {
            public void onNothingSelected(android.widget.AdapterView<?> parent) {}
            public void onItemSelected(android.widget.AdapterView<?> parent, View view, int pos, long id) {
                if (changingChip || editor == null) return;
                try {
                    JSONObject c = new JSONObject(editor.getText().toString());
                    if (!boards[pos].equals(c.optString("board"))) {
                        c.put("board", boards[pos]); editor.setText(c.toString(2));
                        if (!images.isEmpty() && images.get(0).source == null)
                            images.get(0).offset.setText("esp32".equals(boards[pos]) ? "0x1000" : "0x0");
                        if(romButton!=null&&run!=null)refreshControls();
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
        content.addView(label("ESP32: use generated flash offsets and a ROM ELF. AVR: choose one BIN, HEX or ELF image at offset 0."));
        Button about = button("About / notices", v -> new AlertDialog.Builder(this)
                .setTitle("Pinarium Workbench").setMessage("Embedded firmware simulation using Pinarium.\n\nDemo ROM: © 2015–2022 Espressif Systems (Shanghai) Co. Ltd., Apache-2.0.\nDemo firmware: Pinarium examples, built with ESP-IDF.\n\nSources and notices: github.com/DevAlisina/Pinarium")
                .setPositiveButton("OK", null).show());
        content.addView(about);
        setup.addView(scroll(content), new LinearLayout.LayoutParams(-1,-1));
    }
    private void buildMonitor() {
        monitorType = spinner(new String[]{"Devices", "UART0", "Events", "Raw state", "Capabilities", "Physical", "Plot"});
        monitor.addView(monitorType);
        monitorType.setOnItemSelectedListener(new android.widget.AdapterView.OnItemSelectedListener() {
            public void onNothingSelected(android.widget.AdapterView<?> parent) {}
            public void onItemSelected(android.widget.AdapterView<?> parent, View view, int pos, long id) { renderMonitor(); }
        });
        LinearLayout actions = horizontal();
        parameter = button("Set parameter", v -> parameterDialog());
        send = button("Send UART", v -> uartDialog());
        equal(actions, parameter); equal(actions, send); monitor.addView(actions);
        LinearLayout extra=horizontal();
        audio=button("Audio / PCM",v->audioDialog());
        equal(extra,audio);debugButton=button("Debug",v->debugMenu());equal(extra,debugButton);radioMonitor=button("Radio",v->radioMenu());equal(extra,radioMonitor);
        monitor.addView(button("Clear logs",v->worker.clearLogs()));
        monitor.addView(extra);
        devicePane=vertical();
        deviceSelect=spinner(new String[]{"No devices"});
        devicePane.addView(deviceSelect);
        preview=new DevicePreview(this);
        devicePane.addView(preview,new LinearLayout.LayoutParams(-1,dp(130)));
        deviceState=label("");deviceState.setTextIsSelectable(true);deviceState.setTypeface(Typeface.MONOSPACE);
        devicePane.addView(deviceState);
        deviceSelect.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener(){
            public void onNothingSelected(AdapterView<?> parent){}
            public void onItemSelected(AdapterView<?> parent,View view,int pos,long id){if(preview!=null)preview.show("",null);renderDevice();}
        });
        devicePane.setVisibility(View.GONE);
        monitor.addView(scroll(devicePane),new LinearLayout.LayoutParams(-1,0,1));
        output = label(""); output.setTypeface(Typeface.MONOSPACE);
        output.setTextSize(12); output.setTextIsSelectable(true);
        monitor.addView(scroll(output), new LinearLayout.LayoutParams(-1,0,1));
        plotPane=vertical();LinearLayout plotTools=horizontal();
        equal(plotTools,button("Signal",v->chooseSignal()));equal(plotTools,button("Clear",v->plot.clear()));plotPane.addView(plotTools);
        plot=new SignalPlot(this);plotPane.addView(plot,new LinearLayout.LayoutParams(-1,0,1));
        plotPane.setVisibility(View.GONE);monitor.addView(plotPane,new LinearLayout.LayoutParams(-1,0,1));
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
        if (selected == 1) updateCircuitView();
        if (selected == 2) renderMonitor();
    }
    private void syncChip() {
        try {
            String board = new JSONObject(editor.getText().toString()).getString("board");
            for (int i=0;i<boards.length;i++) if (boards[i].equals(board)) {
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
            editor.setText(readText(getAssets().open("demo/circuit.json")));wifiConfig=null;bleElf=null;fullBle=false;
            rom = new SimulationWorker.Source(null,"demo/rom.elf");
            romLabel.setText("Built-in S3 ROM");
            images.clear(); imageList.removeAllViews();
            addRow("0x0",new SimulationWorker.Source(null,"demo/bootloader.bin"),"Bootloader");
            addRow("0x8000",new SimulationWorker.Source(null,"demo/partition-table.bin"),"Partitions");
            addRow("0x10000",new SimulationWorker.Source(null,"demo/app.bin"),"Application");
            syncChip(); refreshSchematic(); notice("Demo ready — press Run");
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
            boolean avr=isAvr(c.getString("board"));
            if (!avr && rom == null) throw new IllegalArgumentException("Choose a ROM ELF or load the demo");
            List<SimulationWorker.Image> selected = new ArrayList<>();
            for (FlashRow row : images) if (row.source != null)
                selected.add(new SimulationWorker.Image(offset(row.offset.getText().toString()),row.source));
            if (selected.isEmpty()) throw new IllegalArgumentException("Choose at least one flash image");
            activeCircuit=c;activeCaps=null;capture=null;deviceIds=new String[0];preview.show("",null);plot.clear();
            busy = true; status.setText("Loading firmware…"); refreshControls(); show(2);
            worker.start(c.toString(),avr?null:rom,selected,avr?null:wifiConfig,avr?null:bleElf,!avr&&fullBle);
        } catch (Exception e) { notice(e.getMessage()); }
    }
    private void updated(String mode, String snapshot, String info, String uart, String events, String message) {
        String previousMode=this.mode;
        this.mode = mode; busy = false;
        this.snapshot = snapshot; this.serial = uart; this.events = events;
        if("idle".equals(mode)){activeCaps=null;activeCircuit=null;}
        if(!message.isEmpty() || !status.getText().toString().startsWith(mode))status.setText(mode + (message.isEmpty() ? "" : " · " + message));
        if(!"idle".equals(mode)&&activeCaps==null&&!capsPending){capsPending=true;worker.inspect("",false,(value,error)->{capsPending=false;if(value!=null)try{activeCaps=new JSONObject(value);Catalog.load(activeCaps);renderMonitor();refreshSchematic();}catch(JSONException ignored){}});}
        clock.setText(info);
        refreshControls();
        if (plot!=null&&activeCaps!=null&&!plot.selection().isEmpty())plot.record(snapshotObject(),activeCaps.optDouble("clock_hz",0));
        if (tab == 2) renderMonitor();
        if(tab==1&&!rawCircuit){if("idle".equals(mode)!= "idle".equals(previousMode))refreshSchematic();else if(!"idle".equals(mode))schematic.live(snapshotObject());}
    }
    private static boolean isAvr(String board){return board.startsWith("arduino-")||board.equals("digispark");}
    private boolean avrBoard(){return chip!=null && chip.getSelectedItem()!=null && isAvr(chip.getSelectedItem().toString());}
    private void refreshControls() {
        boolean idle = !busy && "idle".equals(mode);
        boolean running = "running".equals(mode), paused = "paused".equals(mode);
        run.setEnabled(idle); pause.setEnabled(!busy && (running || paused));
        pause.setText(paused ? "Resume" : "Pause");
        reset.setEnabled(!busy && !idle); stop.setEnabled(!busy && !idle && !"stopped".equals(mode));
        step.setEnabled(!busy&&paused); closeGuest.setEnabled(!busy&&!idle);
        deviceEdit.setEnabled(idle);validate.setEnabled(idle);audio.setEnabled(!busy&&!idle);debugButton.setEnabled(!busy&&!idle);radioSetup.setEnabled(idle && !avrBoard());radioMonitor.setEnabled(!busy&&!idle && !avrBoard());
        demo.setEnabled(idle); chip.setEnabled(idle); romButton.setEnabled(idle && !avrBoard()); addImage.setEnabled(idle);
        editor.setEnabled(idle);

        for (FlashRow row : images) { row.offset.setEnabled(idle); row.choose.setEnabled(idle); row.remove.setEnabled(idle); }
        parameter.setEnabled(!busy && !idle); send.setEnabled(!busy && (running || paused));
    }
    private void renderMonitor() {
        if (output == null || monitorType == null) return;
        int selected=monitorType.getSelectedItemPosition();
        ((View)devicePane.getParent()).setVisibility(selected==0?View.VISIBLE:View.GONE);
        ((View)output.getParent()).setVisibility(selected==0||selected==6?View.GONE:View.VISIBLE);
        if(plotPane!=null)plotPane.setVisibility(selected==6?View.VISIBLE:View.GONE);
        if(selected==6)return;
        if(selected==0){renderDeviceList();renderDevice();return;}
        String text=selected==1?serial:selected==2?events:selected==4?(activeCaps==null?"No capabilities loaded":pretty(activeCaps)):snapshot;
        if(selected==5){try{JSONObject physical=new JSONObject(snapshot).optJSONObject("physical");text=physical==null?"No physical subsystem in this session":pretty(physical);}catch(Exception e){text="No physical state";}}
        if(!text.contentEquals(output.getText()))output.setText(text);
    }
    private void chooseSignal(){
        String[] names=SignalPlot.values(snapshotObject()).keySet().toArray(new String[0]);
        if(names.length==0){notice("Start a simulation to inspect numeric signals");return;}
        new AlertDialog.Builder(this).setTitle("Plot signal").setItems(names,(d,i)->{plot.select(names[i]);if(activeCaps!=null)plot.record(snapshotObject(),activeCaps.optDouble("clock_hz",0));}).setNegativeButton("Cancel",null).show();
    }
    private void parameterDialog() {
        if(activeCircuit==null)return;
        List<JSONObject> list=Catalog.devices(activeCircuit);
        ArrayList<String> ids=new ArrayList<>();
        for(JSONObject item:list)ids.add(item.optString("id"));
        JSONObject physical=activeCircuit.optJSONObject("physical");
        ArrayList<JSONObject> physicalItems=new ArrayList<>();
        ArrayList<String> physicalKeys=new ArrayList<>();
        if(physical!=null){
            for(String group:new String[]{"actuators","batteries"}){
                JSONArray array=physical.optJSONArray(group);if(array==null)continue;
                for(int i=0;i<array.length();i++){
                    JSONObject item=array.optJSONObject(i);if(item==null)continue;
                    physicalItems.add(item);physicalKeys.add(group.equals("actuators")?"load_nm":"base_load_a");
                    ids.add(item.optString("id")+" · "+(group.equals("actuators")?"Mechanical load":"Battery load"));
                }
            }
        }
        if(ids.isEmpty()){notice("No components in this session");return;}
        new AlertDialog.Builder(this).setTitle("Select component").setItems(ids.toArray(new String[0]),(d,index)->{
            if(index<list.size()){runtimeParameter(list.get(index));return;}
            int i=index-list.size();String id=physicalItems.get(i).optString("id"),key=physicalKeys.get(i);
            Object initial=physicalItems.get(i).opt(key);
            try{JSONObject state=new JSONObject(snapshot).optJSONObject("physical");JSONObject group=state==null?null:state.optJSONObject(key.equals("load_nm")?"actuators":"batteries");JSONObject item=group==null?null:group.optJSONObject(id);if(item!=null)initial=item.opt(key);}catch(Exception ignored){}
            EditText value=field("JSON number",initial==null?"0":initial.toString(),true);
            new AlertDialog.Builder(this).setTitle(id+" · "+key).setView(value).setPositiveButton("Apply",(dlg,pos)->worker.setParameter(id,key,value.getText().toString())).setNegativeButton("Cancel",null).show();
        }).show();
    }
    private void notice(String message) { status.setText(message == null ? "Operation failed" : message); }
    private void pick(int code,String type) {
        if (code!=PICK_PCM && (busy || !"idle".equals(mode))) { notice("Close the session before changing input files"); return; }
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
            if(request==PICK_BLE_ELF){bleElf=new SimulationWorker.Source(uri,null);fullBle=false;notice("BLE ELF: "+filename(uri));return;}
            if(request==PICK_PCM){worker.queuePcm(pcmPort,uri,(value,error)->notice(error==null?value:error));return;}
            if(request==SAVE_VCD){final byte[] bytes=vcdExport.getBytes(StandardCharsets.UTF_8);new Thread(()->{try(OutputStream out=getContentResolver().openOutputStream(uri,"wt")){if(out==null)throw new IOException("Cannot open VCD output");out.write(bytes);runOnUiThread(()->notice("VCD exported"));}catch(Exception e){runOnUiThread(()->notice(e.getMessage()));}},"vcd-export").start();return;}
            if(request==SAVE_WAV){if(capture!=null)worker.saveAudio(uri,capture,(value,error)->notice(error==null?value:error));return;}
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
                        runOnUiThread(()->{if(!isDestroyed()&&"idle".equals(mode)){editor.setText(text);syncChip();refreshSchematic();notice("Circuit opened");}});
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

    private static String pretty(JSONObject obj){try{return obj.toString(2);}catch(Exception e){return obj.toString();}}
    private JSONObject draft()throws JSONException{return new JSONObject(editor.getText().toString());}
    private void validateDraft(){
        try{worker.inspect(draft().toString(),true,(value,error)->{
            if(error!=null)notice(error);
            else {notice("Circuit valid");new AlertDialog.Builder(this).setTitle("Circuit validation").setMessage("Accepted by the Pinarium engine.").setPositiveButton("OK",null).show();}
        });}catch(Exception e){notice(e.getMessage());}
    }
    private void inspectCapabilities(){
        try{
            String board=draft().getString("board");
            String empty=new JSONObject().put("board",board).put("components",new JSONArray()).put("connections",new JSONArray()).toString();
            worker.inspect(empty,"idle".equals(mode),(value,error)->{
                if(error!=null){notice(error);return;}
                try{new AlertDialog.Builder(this).setTitle("Chip capabilities · ABI "+PinariumSession.abiVersion())
                        .setMessage(pretty(new JSONObject(value))).setPositiveButton("OK",null).show();}
                catch(Exception e){notice(e.getMessage());}
            });
        }catch(Exception e){notice(e.getMessage());}
    }
    private void stepDialog(){
        EditText count=field("Scheduling steps","1000",false);count.setInputType(InputType.TYPE_CLASS_NUMBER);
        new AlertDialog.Builder(this).setTitle("Execute a bounded step").setView(count).setPositiveButton("Step",(d,w)->{
            try{long n=Long.parseLong(count.getText().toString());if(n<1||n>250000)throw new IllegalArgumentException("Use 1–250000 steps");worker.step(n);}catch(Exception e){notice(e.getMessage());}
        }).setNegativeButton("Cancel",null).show();
    }
    private void budgetDialog(){
        EditText count=field("Steps per execution slice","25000",false);count.setInputType(InputType.TYPE_CLASS_NUMBER);
        new AlertDialog.Builder(this).setTitle("Execution budget").setView(count).setPositiveButton("Set",(d,w)->{
            try{long n=Long.parseLong(count.getText().toString());if(n<1||n>250000)throw new IllegalArgumentException("Use 1–250000 steps");worker.setBudget(n);notice("Budget: "+n);}catch(Exception e){notice(e.getMessage());}
        }).setNegativeButton("Cancel",null).show();
    }
    private void editDevices(){
        try{
            JSONObject c=draft();String board=c.getString("board");
            String empty=new JSONObject().put("board",board).put("components",new JSONArray()).put("connections",new JSONArray()).put("models",c.optJSONArray("models")==null?new JSONArray():c.optJSONArray("models")).toString();
            worker.inspect(empty,true,(value,error)->{
                if(error!=null){notice(error);return;}
                if(!"idle".equals(mode))return;
                try{JSONObject caps=new JSONObject(value);Catalog.load(caps);deviceList(c,caps);}catch(Exception e){notice(e.getMessage());}
            });
        }catch(Exception e){notice(e.getMessage());}
    }
    private void deviceList(JSONObject c,JSONObject caps){
        List<JSONObject> items=Catalog.devices(c);
        String[] labels=new String[items.size()+1];labels[0]="+ Add device";
        for(int i=0;i<items.size();i++)labels[i+1]=items.get(i).optString("id")+" · "+Catalog.type(items.get(i));
        new AlertDialog.Builder(this).setTitle("Circuit devices").setItems(labels,(d,i)->{
            if(i==0){String[] names=Catalog.names(caps);new AlertDialog.Builder(this).setTitle("Choose model").setItems(names,(dialog,index)->deviceForm(c,caps,names[index],null)).show();}
            else {
                JSONObject item=items.get(i-1);
                new AlertDialog.Builder(this).setTitle(item.optString("id")).setItems(new String[]{"Edit configuration / wiring","Remove"},(dialog,index)->{
                    if(index==0)deviceForm(c,caps,Catalog.type(item),item);
                    else try{Catalog.remove(c,item.getString("id"));editor.setText(pretty(c));refreshSchematic();notice("Device removed");}catch(Exception e){notice(e.getMessage());}
                }).show();
            }
        }).setNegativeButton("Close",null).show();
    }
    private void deviceForm(JSONObject original,JSONObject caps,String type,JSONObject old){
        Catalog.Entry entry=Catalog.get(type);
        if(entry==null){notice("Unknown model; use the JSON editor");return;}
        try{
            LinearLayout form=vertical();form.setPadding(dp(16),dp(4),dp(16),dp(8));
            EditText id=field("Unique component ID",old==null?type+"_"+(Catalog.devices(original).size()+1):old.getString("id"),false);
            form.addView(label("ID"));form.addView(id);
            JSONObject model=entry.model();
            JSONObject saved=old==null?null:old.optJSONObject("model");
            if(saved!=null){java.util.Iterator<String> keys=saved.keys();while(keys.hasNext()){String key=keys.next();model.put(key,saved.get(key));}}
            form.addView(label("Model configuration"));
            JsonFields config=new JsonFields(this,form,model,caps,false);
            JsonFields connection=null;
            if(old!=null)id.setEnabled(false);
            if(entry.bus.isEmpty()){
                form.addView(label("Connect terminals in the Digital schematic after adding the device."));
            } else {
                JSONObject conn=old==null?Catalog.connection(entry,caps):old.getJSONObject("connection");
                form.addView(label("Bus and routing · "+entry.bus));
                connection=new JsonFields(this,form,conn,caps,true);
            }
            final JsonFields connField=connection;
            AlertDialog dialog=new AlertDialog.Builder(this).setTitle(type).setView(scroll(form)).setPositiveButton("Apply",null).setNegativeButton("Cancel",null).create();
            dialog.setOnShowListener(ignored->dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{
                try{
                    JSONObject c=new JSONObject(original.toString());String name=id.getText().toString().trim();
                    if(name.isEmpty()||name.contains(".")||(name.equals("esp32")||name.equals("avr")))throw new IllegalArgumentException("Invalid component ID");
                    for(JSONObject item:Catalog.devices(c))if(name.equals(item.optString("id"))&&(old==null||!name.equals(old.optString("id"))))throw new IllegalArgumentException("Duplicate ID");
                    JSONObject m=config.value();
                    if(!type.equals(m.optString("type")))throw new IllegalArgumentException("Model type must remain "+type);
                    JSONObject item=old==null?new JSONObject():new JSONObject(old.toString());
                    item.put("id",name).put("model",m);
                    String group=entry.bus.isEmpty()?"components":"peripherals";
                    if(!entry.bus.isEmpty()){
                        JSONObject conn=connField.value();
                        if(!entry.bus.equals(conn.optString("type")))throw new IllegalArgumentException("Expected "+entry.bus+" connection");
                        item.put("connection",conn);
                    }
                    JSONArray items=Catalog.array(c,group);
                    if(old==null)items.put(item);else{
                        boolean replaced=false;
                        for(int n=0;n<items.length();n++)if(name.equals(items.getJSONObject(n).optString("id"))){items.put(n,item);replaced=true;break;}
                        if(!replaced)throw new IllegalArgumentException("Component not found");
                    }
                    editor.setText(pretty(c));dialog.dismiss();refreshSchematic();notice("Device saved");
                }catch(Exception e){new AlertDialog.Builder(this).setTitle("Invalid input").setMessage(e.getMessage()).setPositiveButton("OK",null).show();}
            }));
            dialog.show();
        }catch(Exception e){notice(e.getMessage());}
    }
    private void renderDeviceList(){
        List<JSONObject> items=activeCircuit==null?java.util.Collections.emptyList():Catalog.devices(activeCircuit);
        String[] ids=new String[items.size()];String[] labels=new String[items.size()];
        for(int i=0;i<items.size();i++){ids[i]=items.get(i).optString("id");labels[i]=ids[i]+" · "+Catalog.type(items.get(i));}
        if(!Arrays.equals(ids,deviceIds)){
            String previous=deviceSelect.getSelectedItemPosition()>=0&&deviceSelect.getSelectedItemPosition()<deviceIds.length?deviceIds[deviceSelect.getSelectedItemPosition()]:"";
            deviceIds=ids;
            ArrayAdapter<String> adapter=new ArrayAdapter<>(this,android.R.layout.simple_spinner_item,ids.length==0?new String[]{"No devices"}:labels);
            adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);deviceSelect.setAdapter(adapter);
            for(int i=0;i<ids.length;i++)if(ids[i].equals(previous))deviceSelect.setSelection(i);
        }
    }
    private JSONObject componentState(String id){
        try{JSONObject s=new JSONObject(snapshot);
            for(String key:new String[]{"components","peripherals"}){JSONObject o=s.optJSONObject(key);if(o!=null&&o.has(id))return o.optJSONObject(id);}
        }catch(Exception ignored){}return null;
    }
    private void renderDevice(){
        if(preview==null||deviceState==null||deviceSelect==null)return;
        int i=deviceSelect.getSelectedItemPosition();
        if(i<0||i>=deviceIds.length||activeCircuit==null){preview.show("",null);deviceState.setText("");return;}
        String id=deviceIds[i],type="";
        for(JSONObject item:Catalog.devices(activeCircuit))if(id.equals(item.optString("id"))){type=Catalog.type(item);break;}
        JSONObject state=componentState(id);preview.show(type,state);
        if(state!=null)try{JSONObject details=new JSONObject(state.toString());if("ssd1306".equals(type)||"st7789".equals(type)||"ili9341".equals(type))details.remove("pixels");deviceState.setText(pretty(details));}
        catch(JSONException ignored){}else deviceState.setText("No state");
    }
    private void runtimeParameter(JSONObject item){
        String id=item.optString("id");Catalog.Entry e=Catalog.get(Catalog.type(item));
        String[] keys=e==null?new String[0]:e.keys();
        if(keys.length==0){new AlertDialog.Builder(this).setTitle(id).setMessage("This model has no listed writable runtime parameters.").setNeutralButton("Raw parameter",(d,w)->rawParameter(id)).setPositiveButton("Close",null).show();return;}
        new AlertDialog.Builder(this).setTitle(id+" · parameter").setItems(keys,(d,i)->{
            String key=keys[i];JSONObject s=componentState(id);Object current=s==null?null:s.opt(key);
            if(current instanceof Boolean){
                new AlertDialog.Builder(this).setTitle(id+" · "+key).setItems(new String[]{"false","true"},(dlg,pos)->worker.setParameter(id,key,pos==0?"false":"true")).show();return;
            }
            if(key.equals("drive")){String[] drives={"low","high","high-z"};new AlertDialog.Builder(this).setTitle("Drive state").setItems(drives,(dlg,pos)->worker.setParameter(id,key,JSONObject.quote(drives[pos]))).show();return;}
            if(key.equals("step")){
                new AlertDialog.Builder(this).setTitle("Encoder transition").setItems(new String[]{"−1","+1"},(dlg,pos)->worker.setParameter(id,key,pos==0?"-1":"1")).show();return;
            }
            String def=current==null||current==JSONObject.NULL?(key.equals("send")||key.equals("response")?"[]":key.equals("registers")?"{}":"0"):current.toString();
            EditText value=field("JSON value",def,true);
            new AlertDialog.Builder(this).setTitle(id+" · "+key).setView(value).setPositiveButton("Apply",(dlg,pos)->worker.setParameter(id,key,value.getText().toString())).setNegativeButton("Cancel",null).show();
        }).setNeutralButton("Raw parameter",(d,w)->rawParameter(id)).show();
    }
    private void rawParameter(String id){
        LinearLayout form=vertical();EditText key=field("Parameter","",false),value=field("JSON value","",true);
        form.addView(key);form.addView(value);
        new AlertDialog.Builder(this).setTitle(id).setView(form).setPositiveButton("Apply",(d,w)->worker.setParameter(id,key.getText().toString(),value.getText().toString())).setNegativeButton("Cancel",null).show();
    }
    private String[] ports(String key){
        JSONArray a=activeCaps==null?null:activeCaps.optJSONArray(key);
        if(a==null||a.length()==0)return new String[]{"0"};
        String[] values=new String[a.length()];for(int i=0;i<values.length;i++)values[i]=a.optString(i);return values;
    }
    private void uartDialog(){
        LinearLayout form=vertical();form.setPadding(dp(16),0,dp(16),0);
        Spinner port=spinner(ports("uart_ports"));form.addView(label("UART input controller"));form.addView(port);
        Spinner encoding=spinner(new String[]{"UTF-8","Hexadecimal bytes"});form.addView(encoding);
        EditText value=field("Input","",true);form.addView(value);
        new AlertDialog.Builder(this).setTitle("Send UART").setView(form).setPositiveButton("Send",(d,w)->{
            try{
                String input=value.getText().toString();byte[] bytes;
                if(encoding.getSelectedItemPosition()==0)bytes=input.getBytes(StandardCharsets.UTF_8);
                else{String hex=input.replaceAll("\\s+","");if(hex.length()%2!=0||!hex.matches("[0-9a-fA-F]*"))throw new IllegalArgumentException("Invalid hexadecimal bytes");bytes=new byte[hex.length()/2];for(int i=0;i<bytes.length;i++)bytes[i]=(byte)Integer.parseInt(hex.substring(i*2,i*2+2),16);}
                worker.send(Integer.parseInt(port.getSelectedItem().toString()),bytes);
            }catch(Exception e){notice(e.getMessage());}
        }).setNegativeButton("Cancel",null).show();
    }
    private void audioDialog(){
        new AlertDialog.Builder(this).setTitle("I²S / PCM").setItems(new String[]{"Queue stereo PCM file (S16LE)","Cancel pending input","Inspect / export captured PCM"},(d,i)->{
            if(i==0){
                String[] ports=ports("i2s_ports");new AlertDialog.Builder(this).setTitle("I²S input controller · raw stereo PCM").setItems(ports,(dialog,pos)->{pcmPort=Integer.parseInt(ports[pos]);pick(PICK_PCM,"*/*");}).show();
            }else if(i==1)worker.cancelPcm();
            else worker.audio((value,error)->{if(error!=null){notice(error);return;}capture=value;showCapture(value);});
        }).setNegativeButton("Close",null).show();
    }
    private void showCapture(PinariumSession.AudioSnapshot audio){
        int size=audio.pcm().length;
        AlertDialog.Builder b=new AlertDialog.Builder(this).setTitle("Captured mono PCM")
          .setMessage("Sample rate: "+audio.sampleRate+" Hz\nTotal frames: "+audio.totalFrames+"\nRetained bytes: "+size+(size==0?"\nNo samples available. PCM capture is supported on ESP32-S3.":""))
          .setNegativeButton("Close",null);
        if(size>0)b.setPositiveButton("Export WAV",(d,w)->{
            Intent intent=new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("audio/wav").putExtra(Intent.EXTRA_TITLE,"pinarium-capture.wav");
            try{startActivityForResult(intent,SAVE_WAV);}catch(Exception e){notice(e.getMessage());}
        }).setNeutralButton("Play tail",(d,w)->playCapture(audio));
        b.show();
    }
    private void releasePlayer(){if(player!=null){player.release();player=null;}}
    private void playCapture(PinariumSession.AudioSnapshot audio){
        releasePlayer();
        try{
            File file=new File(getCacheDir(),"capture.wav");
            try(OutputStream out=new FileOutputStream(file)){SimulationWorker.writeWav(out,audio.pcm(),audio.sampleRate);}
            player=new android.media.MediaPlayer();player.setDataSource(file.getAbsolutePath());
            player.setOnPreparedListener(p->p.start());player.setOnCompletionListener(p->{if(player==p)releasePlayer();});
            player.setOnErrorListener((p,what,extra)->{if(player==p)releasePlayer();notice("Audio playback failed");return true;});
            player.prepareAsync();
        }catch(Exception e){releasePlayer();notice(e.getMessage());}
    }

    private void debugMenu(){
        String[] options={"Start logic capture","Stop logic capture","View waveforms","Export VCD","Set breakpoints","Set word watchpoints","CPU registers","Read memory words","Enable UART TX capture","Read UART TX bytes","Disable UART TX capture"};
        new AlertDialog.Builder(this).setTitle("Debugger").setItems(options,(d,i)->{
            switch(i){
                case 0: debugInput("Trace net names (empty = all)","",text->{JSONArray names=new JSONArray();for(String name:text.split(","))if(!name.trim().isEmpty())names.put(name.trim());debugRequest(new JSONObject().put("op","trace-start").put("nets",names).put("capacity",32768),false);});break;
                case 1: debugSimple("trace-stop",false);break;
                case 2: worker.debug("{\"op\":\"trace-read\"}",(value,error)->{if(error!=null){notice(error);return;}try{JSONObject data=new JSONObject(value);WaveformView wave=new WaveformView(this,data);LinearLayout panel=vertical();panel.addView(label("Cycles "+data.optLong("start_cycle")+"–"+data.optLong("end_cycle")+(data.optBoolean("overflow")?" · capacity reached":"")));panel.addView(wave,new LinearLayout.LayoutParams(-1,-2));new AlertDialog.Builder(this).setTitle("Logic capture").setView(scroll(panel)).setPositiveButton("Close",null).show();}catch(Exception e){notice(e.getMessage());}});break;
                case 3: worker.debug("{\"op\":\"trace-vcd\"}",(value,error)->{if(error!=null){notice(error);return;}try{vcdExport=new JSONObject(value).getString("vcd");Intent intent=new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE,"pinarium.vcd");startActivityForResult(intent,SAVE_VCD);}catch(Exception e){notice(e.getMessage());}});break;
                case 4: case 5: debugInput("Addresses, comma separated (empty clears)","",text->{JSONArray addresses=new JSONArray();for(String item:text.split(","))if(!item.trim().isEmpty())addresses.put(address(item));debugRequest(new JSONObject().put("op",i==4?"breakpoints":"watchpoints").put("addresses",addresses),false);});break;
                case 6: debugSimple("registers",true);break;
                case 7: debugInput("Aligned address, word count","0x0,16",text->{String[] parts=text.split(",");if(parts.length!=2)throw new IllegalArgumentException("Enter address,count");debugRequest(new JSONObject().put("op","memory").put("address",address(parts[0])).put("words",Integer.parseInt(parts[1].trim())),true);});break;
                case 8: case 10: try{debugRequest(new JSONObject().put("op","uart-capture").put("enabled",i==8),false);}catch(Exception e){notice(e.getMessage());}break;
                case 9: String[] choices=ports("uart_ports");new AlertDialog.Builder(this).setTitle("UART TX FIFO writes").setItems(choices,(dialog,pos)->{try{debugRequest(new JSONObject().put("op","uart-read").put("port",Integer.parseInt(choices[pos])),true);}catch(Exception e){notice(e.getMessage());}}).show();break;
            }
        }).setNegativeButton("Close",null).show();
    }
    private interface DebugInput{void accept(String text)throws Exception;}
    private void debugInput(String title,String initial,DebugInput action){
        EditText field=field(title,initial,true);
        new AlertDialog.Builder(this).setTitle(title).setView(field).setPositiveButton("Apply",(d,w)->{try{action.accept(field.getText().toString());}catch(Exception e){notice(e.getMessage());}}).setNegativeButton("Cancel",null).show();
    }
    private static long address(String input){long value=offset(input);if(value>0xffffffffL)throw new IllegalArgumentException("32-bit address required");return value;}
    private void debugSimple(String op,boolean display){try{debugRequest(new JSONObject().put("op",op),display);}catch(Exception e){notice(e.getMessage());}}
    private void debugRequest(JSONObject request,boolean display){
        worker.debug(request.toString(),(value,error)->{
            if(error!=null){notice(error);return;}
            if(!display){notice("Debugger: "+request.optString("op"));return;}
            try{
                JSONObject result=new JSONObject(value);String message=result.optString("registers",result.optString("memory",pretty(result)));
                if(result.has("bytes")){JSONArray bytes=result.getJSONArray("bytes");StringBuilder hex=new StringBuilder();for(int i=0;i<bytes.length();i++){hex.append(String.format(java.util.Locale.ROOT,"%02X ",bytes.getInt(i)));if(i%16==15)hex.append('\n');}message="Dropped: "+result.optLong("dropped")+"\n"+hex;}
                TextView text=label(message);text.setTypeface(Typeface.MONOSPACE);text.setTextIsSelectable(true);
                new AlertDialog.Builder(this).setTitle(request.optString("op")).setView(scroll(text)).setPositiveButton("Close",null).show();
            }catch(Exception e){notice(e.getMessage());}
        });
    }
    private void radioSetupDialog(){
        String[] options={"Configure virtual Wi-Fi access point","Choose BLE application ELF","Enable full BLE controller (ESP32-C3)","Clear radio configuration"};
        new AlertDialog.Builder(this).setTitle("Virtual radio").setItems(options,(d,i)->{
            if(i==0)wifiDialog(false);
            else if(i==1)pick(PICK_BLE_ELF,"*/*");
            else if(i==2){if(!"esp32-c3".equals(chip.getSelectedItem().toString())){notice("Full BLE controller requires ESP32-C3");return;}fullBle=true;bleElf=null;notice("Full BLE controller selected");}
            else{wifiConfig=null;bleElf=null;fullBle=false;notice("Virtual radio configuration cleared");}
        }).setNegativeButton("Close",null).show();
    }
    private void wifiDialog(boolean active){
        LinearLayout form=vertical();form.setPadding(dp(16),0,dp(16),0);
        EditText ssid=field("SSID","Pinarium",false),channel=field("Channel","6",false),pass=field("Passphrase (optional)","",false);
        channel.setInputType(InputType.TYPE_CLASS_NUMBER);pass.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        form.addView(label("SSID"));form.addView(ssid);form.addView(label("Channel (1–13)"));form.addView(channel);form.addView(label("WPA2 passphrase"));form.addView(pass);
        new AlertDialog.Builder(this).setTitle("Isolated virtual access point").setView(form).setPositiveButton("Apply",(d,w)->{
            try{
                String name=ssid.getText().toString(),password=pass.getText().toString();int ch=Integer.parseInt(channel.getText().toString());
                if(name.isEmpty()||name.getBytes(StandardCharsets.UTF_8).length>32||ch<1||ch>13||(!password.isEmpty()&&(password.getBytes(StandardCharsets.UTF_8).length<8||password.getBytes(StandardCharsets.UTF_8).length>63)))throw new IllegalArgumentException("Invalid access point settings");
                JSONObject req=new JSONObject().put("op","wifi-ap").put("ssid",name).put("channel",ch);if(!password.isEmpty())req.put("passphrase",password);
                if(active)radioRequest(req.toString());else{wifiConfig=req.toString();notice("Virtual AP configured: "+name);}
            }catch(Exception e){notice(e.getMessage());}
        }).setNegativeButton("Cancel",null).show();
    }
    private void radioMenu(){
        new AlertDialog.Builder(this).setTitle("Virtual radio").setItems(new String[]{"Configure Wi-Fi AP","BLE status","BLE peer command","Read BLE logs"},(d,i)->{
            if(i==0)wifiDialog(true);
            else if(i==1)radioRequest("{\"op\":\"ble-status\"}");
            else if(i==2)debugInput("Virtual BLE peer command","",value->radioRequest(new JSONObject().put("op","ble-command").put("command",value).toString()));
            else radioRequest("{\"op\":\"ble-logs\"}");
        }).setNegativeButton("Close",null).show();
    }
    private void radioRequest(String request){
        worker.network(request,(value,error)->{
            if(error!=null){notice(error);return;}
            try{TextView text=label(pretty(new JSONObject(value)));text.setTypeface(Typeface.MONOSPACE);text.setTextIsSelectable(true);new AlertDialog.Builder(this).setTitle("Virtual radio").setView(scroll(text)).setPositiveButton("Close",null).show();}
            catch(Exception e){notice(e.getMessage());}
        });
    }
    private void restoreDraft() {
        editor.setText(getPreferences(MODE_PRIVATE).getString("circuit",INITIAL));
        syncChip();
    }
    @Override protected void onStop() {
        super.onStop();
        getPreferences(MODE_PRIVATE).edit().putString("circuit",editor.getText().toString()).apply();
        if ("running".equals(mode) || busy) worker.pause();
        releasePlayer();
    }
    @Override public void onConfigurationChanged(Configuration config) { super.onConfigurationChanged(config); }
    @Override protected void onDestroy() {
        releasePlayer();worker.close(); super.onDestroy();
    }
}
