package io.github.devalisina.pinarium.workbench;

import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.PointF;
import android.view.View;
import android.widget.*;
import java.util.*;
import org.json.*;

/** Native schematic editor; the JSON document remains the single source of truth. */
final class SchematicEditor extends LinearLayout {
    interface Host {
        void changed(JSONObject document);
        void addDevice();
        void editDevice(String id);
        void message(String text);
    }
    private final Host host;
    private final CircuitCanvas canvas;
    private final SharedPreferences prefs;
    private final Button add,properties,remove,wire,disconnect,net;
    private final TextView selection;
    private JSONObject document=new JSONObject(),caps=new JSONObject(),state=new JSONObject();
    private int page=0;
    private boolean editable=true, wiring;
    private String selected="";
    SchematicEditor(Context context,Host host){
        super(context);this.host=host;setOrientation(VERTICAL);
        prefs=context.getSharedPreferences("schematic-layout",Context.MODE_PRIVATE);
        LinearLayout modes=new LinearLayout(context);
        for(int i=0;i<3;i++){final int index=i;Button b=button(new String[]{"Digital","Analog","Physical"}[i],v->{page=index;selected="";wiring=false;refresh();});modes.addView(b,new LayoutParams(0,-2,1));}
        addView(modes);
        LinearLayout toolbar=new LinearLayout(context);
        add=button("Add",v->add());properties=button("Properties",v->properties());remove=button("Remove",v->remove());
        wire=button("Wire",v->{wiring=!wiring;canvasMode();});disconnect=button("Wires",v->wires());
        net=button("Net",v->editNet(-1));
        for(Button b:new Button[]{add,properties,remove,wire,disconnect,net,button("Fit",v->fit())})toolbar.addView(b);
        HorizontalScrollView scroll=new HorizontalScrollView(context);scroll.setFillViewport(false);scroll.addView(toolbar);addView(scroll);
        selection=new TextView(context);selection.setText("Tap a block to select");addView(selection);
        canvas=new CircuitCanvas(context,new CircuitCanvas.Listener(){
            public void selected(String key){selected=key;controls();}
            public void connect(String first,String second){
                if(!editable)return;
                try{JSONObject next=copy();if(page==0)Schematic.connectDigital(next,first,second);else if(page==1)Schematic.connectAnalog(next,first,second);else return;commit(next);}
                catch(Exception e){host.message(e.getMessage());}
            }
            public void moved(String key,float x,float y){prefs.edit().putString(positionKey(key),x+","+y).apply();}
        });
        addView(canvas,new LayoutParams(-1,0,1));controls();
    }
    private Button button(String text,View.OnClickListener listener){Button b=new Button(getContext());b.setAllCaps(false);b.setText(text);b.setOnClickListener(listener);return b;}
    void document(JSONObject c,JSONObject capabilities,JSONObject snapshot,boolean editable){
        this.document=c;this.caps=capabilities==null?new JSONObject():capabilities;this.state=snapshot==null?new JSONObject():snapshot;this.editable=editable;
        if(!editable)wiring=false;refresh();
    }
    void live(JSONObject snapshot){state=snapshot;canvas.setLive(graph());}
    private CircuitCanvas.Graph graph(){return page==0?Schematic.digital(document,caps,state):page==1?Schematic.analogGraph(document,state):Schematic.physicalGraph(document,state);}
    private String positionKey(String key){return document.optString("board")+"|"+page+"|"+key;}
    private void refresh(){
        CircuitCanvas.Graph g=graph();Map<String,PointF> positions=new HashMap<>();boolean found=false;
        for(CircuitCanvas.Block b:g.blocks){
            found|=selected.equals(b.key);
            String value=prefs.getString(positionKey(b.key),"");String[] xy=value.split(",");
            if(xy.length==2)try{float x=Float.parseFloat(xy[0]),y=Float.parseFloat(xy[1]);if(!Float.isNaN(x)&&!Float.isInfinite(x)&&!Float.isNaN(y)&&!Float.isInfinite(y))positions.put(b.key,new PointF(x,y));}catch(NumberFormatException ignored){}
        }
        if(!found)selected="";
        canvas.setGraph(g,positions,editable);canvasMode();controls();
    }
    void fit(){canvas.post(canvas::fit);}
    private void canvasMode(){canvas.setWiring(wiring);wire.setText(wiring?"Cancel wire":"Wire");}
    private void controls(){
        add.setEnabled(editable);properties.setEnabled(!selected.isEmpty()&&!selected.startsWith("board:"));
        remove.setEnabled(editable&&!selected.isEmpty()&&!selected.startsWith("board:"));
        wire.setEnabled(editable&&page!=2);disconnect.setEnabled(editable&&page==0);net.setEnabled(editable&&page==0);
        selection.setText((editable?"":"Live · ")+(selected.isEmpty()?"Tap a block to select":selected));
    }
    private JSONObject copy()throws JSONException{return new JSONObject(document.toString());}
    private void commit(JSONObject next){if(!editable)return;document=next;host.changed(next);refresh();}
    private interface Choice {void accept(int index);}
    private void choose(String title,String[] values,Choice picked){
        new AlertDialog.Builder(getContext()).setTitle(title).setItems(values,(d,i)->picked.accept(i)).setNegativeButton("Cancel",null).show();
    }
    private void add(){
        if(!editable)return;
        if(page==0){host.addDevice();return;}
        if(page==1){
            String[] kinds={"Node","Resistor","Capacitor","Inductor","Current source","Voltage source","Battery source","Diode","GPIO source","Digital receiver","ADC input"};
            choose("Add analog item",kinds,i->{
                try{
                    if(i==0){addNode();return;}
                    String[] groups={"","elements","elements","elements","elements","elements","elements","elements","gpio_drivers","digital_inputs","adc_inputs"};
                    String[] templates={"","{\"type\":\"resistor\",\"a\":\"n1\",\"b\":\"0\",\"ohms\":1000}","{\"type\":\"capacitor\",\"a\":\"n1\",\"b\":\"0\",\"farads\":0.00001,\"initial_v\":0}","{\"type\":\"inductor\",\"a\":\"n1\",\"b\":\"0\",\"henries\":0.001,\"initial_a\":0}","{\"type\":\"current-source\",\"a\":\"0\",\"b\":\"n1\",\"amps\":0.001}","{\"type\":\"voltage-source\",\"a\":\"n1\",\"b\":\"0\",\"volts\":3.3,\"ohms\":1}","{\"type\":\"battery-source\",\"a\":\"n1\",\"b\":\"0\",\"battery\":\"supply\",\"ohms\":1}","{\"type\":\"diode\",\"a\":\"n1\",\"b\":\"0\",\"forward_v\":0.7,\"on_ohms\":1}","{\"net\":\"signal\",\"node\":\"n1\",\"high_v\":3.3,\"ohms\":40}","{\"node\":\"n1\",\"component\":\"receiver\",\"low_v\":0.8,\"high_v\":2}","{\"node\":\"n1\",\"pin\":0}"};
                    JSONObject e=new JSONObject(templates[i]);String first=arrayFirst(Schematic.array(Schematic.obj(Schematic.obj(document,"physical"),"analog"),"nodes"),"n1");
                    for(String key:new String[]{"a","b","node"})if("n1".equals(e.optString(key)))e.put(key,first);
                    if(i==10)e.put("pin",Catalog.first(caps,"adc_pins",0));
                    form("Add "+kinds[i],e,value->{JSONObject c=copy();JSONObject a=Schematic.analog(c);Catalog.array(a,groups[i]).put(value);commit(c);});
                }catch(Exception e){host.message(e.getMessage());}
            });
        }else{
            String[] names={"Battery","DC motor","Servo","Stepper","Encoder feedback","Angle feedback","Current feedback","Integration rate"};
            choose("Add physical item",names,i->{
                try{
                    if(i==7){JSONObject obj=new JSONObject().put("rate_hz",Schematic.obj(document,"physical").optInt("rate_hz",1000));form("Integration rate",obj,value->{JSONObject c=copy();Schematic.physical(c).put("rate_hz",value.getInt("rate_hz"));commit(c);});return;}
                    String[] templates={"{\"id\":\"supply\",\"voltage_v\":6,\"empty_voltage_v\":4,\"capacity_ah\":2,\"internal_ohms\":0.2,\"initial_charge\":1,\"base_load_a\":0}","{\"type\":\"dc-motor\",\"id\":\"motor\",\"driver\":\"driver\",\"channel\":0,\"battery\":\"supply\",\"resistance_ohms\":2,\"inductance_h\":0.001,\"torque_constant\":0.02,\"back_emf_constant\":0.02,\"inertia_kg_m2\":0.0001,\"viscous_friction\":0.0001,\"load_nm\":0}","{\"type\":\"servo\",\"id\":\"servo\",\"driver\":\"controller\",\"channel\":0,\"battery\":\"supply\",\"speed_deg_s\":360,\"stall_torque_nm\":0.2,\"idle_current_a\":0.02,\"stall_current_a\":0.6,\"initial_angle_deg\":0,\"load_nm\":0}","{\"type\":\"stepper\",\"id\":\"stepper\",\"driver\":\"driver\",\"battery\":\"supply\",\"steps_per_revolution\":200,\"speed_deg_s\":360,\"acceleration_deg_s2\":3600,\"holding_torque_nm\":0.2,\"current_a\":0.6,\"load_nm\":0}","{\"type\":\"encoder\",\"source\":\"motor\",\"target\":\"encoder\",\"edges_per_revolution\":48}","{\"type\":\"angle\",\"source\":\"motor\",\"target\":\"angle\"}","{\"type\":\"current\",\"source\":\"supply\",\"target\":\"power\"}"};
                    String group=i==0?"batteries":i<4?"actuators":"feedback";
                    form("Add "+names[i],new JSONObject(templates[i]),value->{JSONObject c=copy();Catalog.array(Schematic.physical(c),group).put(value);commit(c);});
                }catch(Exception e){host.message(e.getMessage());}
            });
        }
    }
    private static String arrayFirst(JSONArray a,String fallback){return a.length()==0?fallback:a.optString(0);}
    private void addNode(){
        EditText input=new EditText(getContext());input.setSingleLine(true);input.setHint("Node name");
        AlertDialog dialog=new AlertDialog.Builder(getContext()).setTitle("Add analog node").setView(input).setPositiveButton("Add",null).setNegativeButton("Cancel",null).create();
        dialog.setOnShowListener(d->dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{try{
            String name=input.getText().toString().trim();JSONObject c=copy();JSONArray nodes=Catalog.array(Schematic.analog(c),"nodes");
            if(name.isEmpty()||name.equals("0")||Schematic.strings(nodes).contains(name))throw new JSONException("Choose a unique non-ground node name");
            nodes.put(name);commit(c);dialog.dismiss();
        }catch(Exception e){input.setError(e.getMessage());}}));dialog.show();
    }
    private interface Apply {void apply(JSONObject value)throws Exception;}
    private void form(String title,JSONObject values,Apply apply){
        if(!editable)return;
        try{
            LinearLayout fields=new LinearLayout(getContext());fields.setOrientation(VERTICAL);int padding=(int)(16*getResources().getDisplayMetrics().density);fields.setPadding(padding,0,padding,padding);
            Map<String,List<String>> choices=new HashMap<>();
            JSONObject p=Schematic.obj(document,"physical"),a=Schematic.obj(p,"analog");
            List<String> nodes=new ArrayList<>();nodes.add("0");nodes.addAll(Schematic.strings(Schematic.array(a,"nodes")));
            for(String key:new String[]{"a","b","node"})choices.put(key,nodes);
            List<String> batteries=new ArrayList<>(),actuators=new ArrayList<>(),devices=new ArrayList<>(),drivers=new ArrayList<>(),nets=new ArrayList<>(),receivers=new ArrayList<>();
            for(String group:new String[]{"batteries","actuators"}){
                JSONArray list=Schematic.array(p,group);
                for(int i=0;i<list.length();i++){JSONObject item=list.optJSONObject(i);if(item!=null)(group.equals("batteries")?batteries:actuators).add(item.optString("id"));}
            }
            for(JSONObject item:Catalog.devices(document)){
                String id=item.optString("id"),type=Catalog.type(item);devices.add(id);drivers.add(id);if(type.equals("digital-io"))receivers.add(id);
            }
            JSONArray netList=Schematic.array(document,"nets");for(int i=0;i<netList.length();i++){JSONObject n=netList.optJSONObject(i);if(n!=null)nets.add(n.optString("id"));}
            choices.put("battery",batteries);choices.put("driver",drivers);choices.put("target",devices);choices.put("component",receivers);choices.put("net",nets);
            List<String> sources=new ArrayList<>(actuators);if("current".equals(values.optString("type")))sources.addAll(batteries);choices.put("source",sources);
            choices.put("pull",Arrays.asList("none","up","down"));
            JsonFields editor=new JsonFields(getContext(),fields,values,caps,false,choices);
            ScrollView scroller=new ScrollView(getContext());scroller.addView(fields);
            AlertDialog dialog=new AlertDialog.Builder(getContext()).setTitle(title).setView(scroller).setPositiveButton("Apply",null).setNegativeButton("Cancel",null).create();
            dialog.setOnShowListener(d->dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{try{apply.apply(editor.value());dialog.dismiss();}catch(Exception e){host.message(e.getMessage());new AlertDialog.Builder(getContext()).setMessage(e.getMessage()).setPositiveButton("OK",null).show();}}));dialog.show();
        }catch(Exception e){host.message(e.getMessage());}
    }
    private JSONObject item(String key)throws JSONException{
        String[] parts=key.split(":",2);if(parts.length!=2)throw new JSONException("Select an item");
        JSONObject parent=page==1?Schematic.obj(Schematic.obj(document,"physical"),"analog"):Schematic.obj(document,"physical");
        return Schematic.array(parent,parts[0]).getJSONObject(Integer.parseInt(parts[1]));
    }
    private void properties(){
        try{
            if(selected.startsWith("device:")){
                String id=selected.substring(7);if(editable){host.editDevice(id);return;}
                for(String group:new String[]{"components","peripherals"}){JSONObject s=Schematic.obj(state,group).optJSONObject(id);if(s!=null){details(id,s);return;}}return;
            }
            if(selected.startsWith("node:")){String name=selected.substring(5);JSONObject v=Schematic.obj(Schematic.obj(Schematic.obj(state,"physical"),"analog"),"nodes_v");details(name,new JSONObject().put("voltage_v",name.equals("0")?0:v.opt(name)==null?JSONObject.NULL:v.opt(name)));return;}
            if(selected.startsWith("net:")){String id=selected.substring(4);JSONArray nets=Schematic.array(document,"nets");for(int i=0;i<nets.length();i++)if(id.equals(nets.getJSONObject(i).optString("id"))){if(editable)editNet(i);else details(id,Schematic.obj(state,"nets").optJSONObject(id));return;}}
            JSONObject current=item(selected);
            if(!editable){
                JSONObject live=Schematic.obj(state,"physical");String[] parts=selected.split(":",2);
                JSONObject value=Schematic.obj(live,parts[0]).optJSONObject(current.optString("id"));details(selected,value==null?current:value);return;
            }
            final String key=selected;String[] parts=key.split(":",2);final int index=Integer.parseInt(parts[1]);
            form("Properties · "+current.optString("type",current.optString("id",parts[0])),current,value->{
                JSONObject c=copy();JSONObject parent=page==1?Schematic.analog(c):Schematic.physical(c);
                Catalog.array(parent,parts[0]).put(index,value);commit(c);
            });
        }catch(Exception e){host.message(e.getMessage());}
    }
    private void details(String title,JSONObject value){new AlertDialog.Builder(getContext()).setTitle(title).setMessage(value==null?"No state":value.toString()).setPositiveButton("OK",null).show();}
    private void editNet(int index){
        if(!editable)return;
        try{
            JSONArray nets=Schematic.array(document,"nets");JSONObject value=index<0?new JSONObject().put("id","net_"+(nets.length()+1)).put("endpoints",new JSONArray()).put("pull","none").put("open_drain",new JSONArray()):nets.getJSONObject(index);
            LinearLayout form=new LinearLayout(getContext());form.setOrientation(VERTICAL);
            int pad=(int)(16*getResources().getDisplayMetrics().density);form.setPadding(pad,0,pad,pad);
            EditText name=new EditText(getContext());name.setSingleLine(true);name.setText(value.optString("id"));name.setEnabled(index<0);form.addView(name);
            TextView title=new TextView(getContext());title.setText("Pull resistor");form.addView(title);
            Spinner pull=new Spinner(getContext());String[] pulls={"none","up","down"};
            ArrayAdapter<String> adapter=new ArrayAdapter<>(getContext(),android.R.layout.simple_spinner_item,pulls);adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);pull.setAdapter(adapter);pull.setSelection(Math.max(0,Arrays.asList(pulls).indexOf(value.optString("pull","none"))));form.addView(pull);
            TextView text=new TextView(getContext());text.setText("Open-drain drivers (connect terminals with Wire first)");form.addView(text);
            List<String> ends=Schematic.strings(Schematic.array(value,"endpoints"));List<String> drains=Schematic.strings(Schematic.array(value,"open_drain"));List<CheckBox> boxes=new ArrayList<>();
            for(String endpoint:ends){CheckBox cb=new CheckBox(getContext());cb.setText(endpoint);cb.setChecked(drains.contains(endpoint));form.addView(cb);boxes.add(cb);}
            ScrollView scroll=new ScrollView(getContext());scroll.addView(form);
            AlertDialog dialog=new AlertDialog.Builder(getContext()).setTitle("Named net").setView(scroll).setPositiveButton("Apply",null).setNegativeButton("Cancel",null).create();
            dialog.setOnShowListener(d->dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{try{
                String id=name.getText().toString().trim();if(id.isEmpty())throw new JSONException("Net name is required");
                JSONObject c=copy();JSONArray arr=Catalog.array(c,"nets");
                for(int i=0;i<arr.length();i++)if(i!=index&&id.equals(arr.getJSONObject(i).optString("id")))throw new JSONException("Duplicate net name");
                JSONArray openDrain=new JSONArray();for(int i=0;i<ends.size();i++)if(boxes.get(i).isChecked())openDrain.put(ends.get(i));
                JSONObject next=new JSONObject(value.toString()).put("id",id).put("pull",pull.getSelectedItem().toString()).put("open_drain",openDrain);
                if(index<0)arr.put(next);else arr.put(index,next);commit(c);dialog.dismiss();
            }catch(Exception ex){name.setError(ex.getMessage());}}));dialog.show();
        }catch(Exception ex){host.message(ex.getMessage());}
    }
    private void remove(){
        if(!editable||selected.isEmpty())return;final String key=selected;
        new AlertDialog.Builder(getContext()).setTitle("Remove "+key+"?").setPositiveButton("Remove",(d,w)->{
            try{
                JSONObject c=copy();
                if(key.startsWith("device:")){Catalog.remove(c,key.substring(7));}
                else if(key.startsWith("net:")){JSONArray nets=Catalog.array(c,"nets");for(int i=nets.length()-1;i>=0;i--)if(key.substring(4).equals(nets.getJSONObject(i).optString("id")))nets.remove(i);}
                else if(key.startsWith("node:")){
                    String n=key.substring(5);if(n.equals("0"))throw new JSONException("Ground cannot be removed");
                    JSONObject a=Schematic.analog(c);for(String group:new String[]{"elements","gpio_drivers","digital_inputs","adc_inputs"}){
                        JSONArray arr=Catalog.array(a,group);for(int i=0;i<arr.length();i++){JSONObject e=arr.getJSONObject(i);if(n.equals(e.optString("a"))||n.equals(e.optString("b"))||n.equals(e.optString("node")))throw new JSONException("Disconnect or remove attached branches first");}
                    }
                    JSONArray nodes=Catalog.array(a,"nodes");for(int i=nodes.length()-1;i>=0;i--)if(n.equals(nodes.optString(i)))nodes.remove(i);
                }else{String[] parts=key.split(":",2);JSONObject parent=page==1?Schematic.analog(c):Schematic.physical(c);Catalog.array(parent,parts[0]).remove(Integer.parseInt(parts[1]));}
                selected="";commit(c);
            }catch(Exception e){host.message(e.getMessage());}
        }).setNegativeButton("Cancel",null).show();
    }
    private void wires(){
        if(!editable)return;
        List<String> names=new ArrayList<>();List<int[]> indices=new ArrayList<>();
        JSONArray pairs=Schematic.array(document,"connections"),nets=Schematic.array(document,"nets");
        for(int i=0;i<pairs.length();i++){JSONArray pair=pairs.optJSONArray(i);if(pair==null)continue;names.add(pair.optString(0)+" ↔ "+pair.optString(1));indices.add(new int[]{0,i,0});}
        for(int i=0;i<nets.length();i++){JSONObject n=nets.optJSONObject(i);JSONArray ends=Schematic.array(n,"endpoints");for(int j=0;j<ends.length();j++){names.add(n.optString("id")+" ↔ "+ends.optString(j));indices.add(new int[]{1,i,j});}}
        if(names.isEmpty()){host.message("No digital wires");return;}
        choose("Remove wire",names.toArray(new String[0]),i->{try{JSONObject c=copy();int[] at=indices.get(i);
            if(at[0]==0)Catalog.array(c,"connections").remove(at[1]);
            else{JSONObject n=Catalog.array(c,"nets").getJSONObject(at[1]);JSONArray ends=Catalog.array(n,"endpoints");String end=ends.optString(at[2]);ends.remove(at[2]);JSONArray drains=Catalog.array(n,"open_drain");for(int j=drains.length()-1;j>=0;j--)if(end.equals(drains.optString(j)))drains.remove(j);}
            commit(c);
        }catch(Exception e){host.message(e.getMessage());}});
    }
}
