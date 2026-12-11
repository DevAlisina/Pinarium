package io.github.devalisina.pinarium.workbench;

import java.util.*;
import org.json.*;

/** Document-to-schematic projection and topology edits. The SDK remains the validator. */
final class Schematic {
    static final int DIGITAL=0xff546e7a, ANALOG=0xff795548, BUS=0xff607d8b, LINK=0xff7b1fa2;
    static JSONArray array(JSONObject obj,String key){JSONArray a=obj==null?null:obj.optJSONArray(key);return a==null?new JSONArray():a;}
    static JSONObject obj(JSONObject parent,String key){JSONObject o=parent==null?null:parent.optJSONObject(key);return o==null?new JSONObject():o;}
    static String prefix(JSONObject c){String board=c.optString("board");return board.startsWith("arduino-")||board.equals("digispark")?"avr.GPIO":"esp32.GPIO";}
    static List<String> strings(JSONArray a){List<String> result=new ArrayList<>();for(int i=0;i<a.length();i++)result.add(a.optString(i));return result;}
    static JSONObject physical(JSONObject c)throws JSONException{JSONObject p=c.optJSONObject("physical");if(p==null){p=new JSONObject();c.put("physical",p);}return p;}
    static JSONObject analog(JSONObject c)throws JSONException{JSONObject p=physical(c),a=p.optJSONObject("analog");if(a==null){a=new JSONObject().put("nodes",new JSONArray());p.put("analog",a);}return a;}
    static int level(String s){if(s==null)return DIGITAL;switch(s){case "high":return 0xff2e7d32;case "low":return 0xff1565c0;case "conflict":return 0xffd32f2f;case "high-z":return 0xff9e9e9e;default:return DIGITAL;}}
    private static String compact(JSONObject o){
        if(o==null)return null;
        for(String k:new String[]{"rpm","voltage_v","angle_deg","distance_cm","temperature_c","on","raw","detected","position_edges","duty_a"}){
            Object v=o.opt(k);if(v!=null&&v!=JSONObject.NULL)return k+": "+(v instanceof Number?String.format(Locale.ROOT,"%.3g",((Number)v).doubleValue()):v.toString());
        }return null;
    }
    static CircuitCanvas.Graph digital(JSONObject c,JSONObject caps,JSONObject state){
        CircuitCanvas.Graph g=new CircuitCanvas.Graph();
        String pre=prefix(c);TreeSet<Integer> pins=new TreeSet<>();
        for(String key:new String[]{"gpio_pins","adc_pins"}){JSONArray list=array(caps,key);for(int i=0;i<list.length();i++)pins.add(list.optInt(i));}
        Map<String,Set<String>> terminals=new LinkedHashMap<>();
        for(JSONObject item:Catalog.devices(c)){
            String id=item.optString("id");Set<String> ports=new LinkedHashSet<>();Catalog.Entry entry=Catalog.get(Catalog.type(item));
            if(entry!=null&&!entry.terminals.isEmpty())ports.addAll(Arrays.asList(entry.terminals.split(" ")));
            terminals.put(id,ports);
        }
        List<String> endpoints=new ArrayList<>();
        JSONArray pairs=array(c,"connections"),nets=array(c,"nets");
        for(int i=0;i<pairs.length();i++){JSONArray a=pairs.optJSONArray(i);if(a!=null)endpoints.addAll(strings(a));}
        for(int i=0;i<nets.length();i++){JSONObject n=nets.optJSONObject(i);endpoints.addAll(strings(array(n,"endpoints")));}
        for(String end:endpoints){
            if(end.startsWith(pre)){try{pins.add(Integer.parseInt(end.substring(pre.length())));}catch(NumberFormatException ignored){}}
            else{int dot=end.indexOf('.');if(dot>0&&terminals.containsKey(end.substring(0,dot)))terminals.get(end.substring(0,dot)).add(end.substring(dot+1));}
        }
        int group=-1,i=0;CircuitCanvas.Block board=null;
        for(int pin:pins){if(i++%16==0){board=g.add("board:"+(++group),c.optString("board"),"GPIO bank "+(group+1));}board.port(pre+pin,"GPIO"+pin);}
        JSONObject states=obj(state,"components"),peripherals=obj(state,"peripherals");
        for(JSONObject item:Catalog.devices(c)){
            String id=item.optString("id"),type=Catalog.type(item);JSONObject conn=item.optJSONObject("connection");
            CircuitCanvas.Block b=g.add("device:"+id,id,type);
            if(conn==null){for(String port:terminals.get(id))b.port(id+"."+port,port);}
            else{
                for(String role:new String[]{"sda","scl","sclk","mosi","miso","cs","tx","rx","pin"}){
                    if(!conn.has(role)||conn.isNull(role))continue;
                    String port="bus:"+id+":"+role;int pin=conn.optInt(role,-1);
                    b.port(port,role.toUpperCase(Locale.ROOT));g.wire(port,pre+pin,role,BUS);
                }
            }
            String live=compact(conn==null?states.optJSONObject(id):peripherals.optJSONObject(id));if(live!=null)g.live.put(b.key,live);
        }
        Map<String,String> levels=new HashMap<>();
        JSONObject resolved=obj(state,"nets");Iterator<String> keys=resolved.keys();
        while(keys.hasNext()){JSONObject n=resolved.optJSONObject(keys.next());if(n!=null)for(String endpoint:strings(array(n,"endpoints")))levels.put(endpoint,n.optString("level"));}
        for(int j=0;j<pairs.length();j++){JSONArray a=pairs.optJSONArray(j);if(a!=null&&a.length()==2)g.wire(a.optString(0),a.optString(1),"",level(levels.get(a.optString(0))));}
        for(int j=0;j<nets.length();j++){JSONObject n=nets.optJSONObject(j);if(n==null)continue;String id=n.optString("id"),port="net:"+id;
            g.add(port,id,"Net · "+n.optString("pull","none")).port(port,"NET");
            for(String end:strings(array(n,"endpoints")))g.wire(port,end,id,level(levels.get(end)));
            JSONObject live=resolved.optJSONObject(id);if(live!=null)g.live.put(port,live.optString("level"));
        }
        return g;
    }
    static CircuitCanvas.Graph analogGraph(JSONObject c,JSONObject state){
        CircuitCanvas.Graph g=new CircuitCanvas.Graph();JSONObject p=obj(c,"physical"),a=obj(p,"analog"),live=obj(state,"physical");
        JSONObject volts=obj(obj(live,"analog"),"nodes_v");
        ArrayList<String> nodes=new ArrayList<>();nodes.add("0");nodes.addAll(strings(array(a,"nodes")));
        for(String n:nodes){String port="node:"+n;g.add(port,n.equals("0")?"GND":n,"Analog node").port(port,"NODE");
            if(n.equals("0"))g.live.put(port,"0 V");else if(volts.has(n))g.live.put(port,String.format(Locale.ROOT,"%.4g V",volts.optDouble(n)));}
        for(String group:new String[]{"elements","gpio_drivers","digital_inputs","adc_inputs"}){
            JSONArray list=array(a,group);
            for(int i=0;i<list.length();i++){JSONObject e=list.optJSONObject(i);if(e==null)continue;String key=group+":"+i;
                String name=e.optString("type",group.equals("gpio_drivers")?"GPIO source":group.equals("digital_inputs")?"Digital receiver":"ADC input");
                CircuitCanvas.Block b=g.add(key,name,group.equals("elements")?"Branch "+(i+1):e.optString("net",e.optString("component",e.optString("pin",""))));
                for(String role:new String[]{"a","b","node"})if(e.has(role)){String port=key+":"+role;b.port(port,role.toUpperCase(Locale.ROOT));g.wire(port,"node:"+e.optString(role),"",ANALOG);}
            }
        }
        return g;
    }
    static CircuitCanvas.Graph physicalGraph(JSONObject c,JSONObject state){
        CircuitCanvas.Graph g=new CircuitCanvas.Graph();JSONObject p=obj(c,"physical"),live=obj(state,"physical");
        for(String group:new String[]{"batteries","actuators"}){
            JSONArray list=array(p,group);
            for(int i=0;i<list.length();i++){JSONObject item=list.optJSONObject(i);if(item==null)continue;String id=item.optString("id"),key=group+":"+i;
                CircuitCanvas.Block b=g.add(key,id,item.optString("type","Battery")).port("physical:"+id,id);
                String value=compact(obj(live,group).optJSONObject(id));if(value!=null)g.live.put(b.key,value);
            }
        }
        for(JSONObject item:Catalog.devices(c)){String id=item.optString("id");g.add("device:"+id,id,Catalog.type(item)).port("device:"+id,"LINK");}
        JSONArray acts=array(p,"actuators");
        for(int i=0;i<acts.length();i++){JSONObject a=acts.optJSONObject(i);if(a==null)continue;String from="physical:"+a.optString("id");g.wire(from,"physical:"+a.optString("battery"),"supply",LINK);g.wire(from,"device:"+a.optString("driver"),"command",BUS);}
        JSONArray feedback=array(p,"feedback");
        for(int i=0;i<feedback.length();i++){JSONObject f=feedback.optJSONObject(i);if(f==null)continue;String key="feedback:"+i;g.add(key,f.optString("type"),"Feedback").port(key+":source","SOURCE").port(key+":target","TARGET");g.wire("physical:"+f.optString("source"),key+":source","",LINK);g.wire(key+":target","device:"+f.optString("target"),"",LINK);}
        return g;
    }
    // Find connected digital endpoints before extending a named net. Never join two named nets implicitly.
    private static Set<String> connected(JSONObject c,String start){
        Set<String> found=new LinkedHashSet<>();found.add(start);boolean change;
        do{change=false;JSONArray pairs=array(c,"connections");
            for(int i=0;i<pairs.length();i++){JSONArray p=pairs.optJSONArray(i);if(p!=null&&p.length()==2&&(found.contains(p.optString(0))||found.contains(p.optString(1)))){change|=found.add(p.optString(0));change|=found.add(p.optString(1));}}
            JSONArray nets=array(c,"nets");
            for(int i=0;i<nets.length();i++){JSONObject n=nets.optJSONObject(i);if(n==null)continue;List<String> ends=strings(array(n,"endpoints"));if(found.contains("net:"+n.optString("id"))||!Collections.disjoint(found,ends)){change|=found.add("net:"+n.optString("id"));change|=found.addAll(ends);}}
        }while(change);return found;
    }
    static void connectDigital(JSONObject c,String a,String b)throws JSONException{
        if(a.equals(b))return;
        if(a.startsWith("bus:")||b.startsWith("bus:")){
            if(b.startsWith("bus:")){String tmp=a;a=b;b=tmp;}
            String pre=prefix(c);if(!b.startsWith(pre))throw new JSONException("Connect routed peripheral terminals to a board pin");
            int separator=a.lastIndexOf(':');if(separator<=4)throw new JSONException("Invalid bus terminal");String[] path={"bus",a.substring(4,separator),a.substring(separator+1)};
            int pin=Integer.parseInt(b.substring(pre.length()));
            JSONArray peripherals=Catalog.array(c,"peripherals");
            for(int i=0;i<peripherals.length();i++){JSONObject item=peripherals.getJSONObject(i);if(path[1].equals(item.optString("id"))){JSONObject connection=item.getJSONObject("connection");if(!connection.has(path[2]))throw new JSONException("Unknown routed terminal");connection.put(path[2],pin);return;}}
            throw new JSONException("Unknown peripheral");
        }
        Set<String> first=connected(c,a),second=connected(c,b);if(!Collections.disjoint(first,second))return;
        String na=null,nb=null;for(String e:first)if(e.startsWith("net:"))na=e;for(String e:second)if(e.startsWith("net:"))nb=e;
        if(na!=null&&nb!=null)throw new JSONException("Named nets cannot be joined; edit net membership");
        if(na!=null||nb!=null){
            String net=na!=null?na:nb,other=na!=null?b:a;JSONArray nets=Catalog.array(c,"nets");
            for(int i=0;i<nets.length();i++){JSONObject n=nets.getJSONObject(i);if(net.equals("net:"+n.optString("id"))){Catalog.array(n,"endpoints").put(other);return;}}
        }else Catalog.array(c,"connections").put(new JSONArray().put(a).put(b));
    }
    static void connectAnalog(JSONObject c,String a,String b)throws JSONException{
        if(b.startsWith("node:")){String tmp=a;a=b;b=tmp;}
        if(!a.startsWith("node:")||b.startsWith("node:"))throw new JSONException("Connect a branch terminal to a node");
        String[] path=b.split(":");if(path.length!=3)throw new JSONException("Choose a branch terminal");
        JSONObject e=Catalog.array(analog(c),path[0]).getJSONObject(Integer.parseInt(path[1]));
        if(!e.has(path[2]))throw new JSONException("Invalid terminal");
        e.put(path[2],a.substring(5));
    }
}
