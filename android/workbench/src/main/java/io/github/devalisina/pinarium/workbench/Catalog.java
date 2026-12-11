package io.github.devalisina.pinarium.workbench;

import java.util.*;
import org.json.*;

/** Editor metadata for the standard SDK catalog. The engine validates every circuit. */
final class Catalog {
    static final class Entry {
        final String name, bus, terminals, defaults, parameters;
        final int address;
        Entry(String n,String b,String t,int a,String d,String p){name=n;bus=b;terminals=t;address=a;defaults=d;parameters=p;}
        JSONObject model() throws JSONException {return new JSONObject(defaults).put("type",name);}
        String[] keys(){return parameters.isEmpty()?new String[0]:parameters.split(" ");}
    }
    private static final Map<String,Entry> entries=new LinkedHashMap<>();
    static void load(JSONObject caps)throws JSONException{
        Map<String,Entry> next=new LinkedHashMap<>();
        JSONArray descriptors=caps.getJSONArray("model_catalog");
        for(int i=0;i<descriptors.length();i++){
            JSONObject d=descriptors.getJSONObject(i);
            if(!d.has("defaults"))continue;
            String name=d.getString("name"),bus=d.optString("bus");
            StringBuilder terminals=new StringBuilder(),parameters=new StringBuilder();
            JSONArray pins=d.optJSONArray("terminals"),runtime=d.optJSONArray("runtime");
            if(pins!=null)for(int j=0;j<pins.length();j++){if(j>0)terminals.append(' ');terminals.append(pins.getString(j));}
            if(runtime!=null)for(int j=0;j<runtime.length();j++){if(j>0)parameters.append(' ');parameters.append(runtime.getString(j));}
            next.put(name,new Entry(name,bus,terminals.toString(),d.optInt("address"),d.getJSONObject("defaults").toString(),parameters.toString()));
        }
        entries.clear();entries.putAll(next);
    }
    static Entry get(String name){return entries.get(name);}
    static String[] names(JSONObject caps){
        ArrayList<String> names=new ArrayList<>();
        for(String key:new String[]{"component_models","peripheral_models"}){
            JSONArray list=caps.optJSONArray(key);
            if(list!=null)for(int i=0;i<list.length();i++){
                String name=list.optString(i);Entry entry=entries.get(name);
                if(entry!=null&&"avr".equals(caps.optString("architecture"))){
                    String keyForBus="i2c".equals(entry.bus)?"i2c_buses":"spi".equals(entry.bus)?"spi_hosts":"uart".equals(entry.bus)?"uart_ports":null;
                    JSONArray controllers=keyForBus==null?null:caps.optJSONArray(keyForBus);
                    if("rmt".equals(entry.bus)||(controllers!=null&&controllers.length()==0))continue;
                }
                names.add(name);
            }
        }
        return names.toArray(new String[0]);
    }
    static JSONArray array(JSONObject object,String key)throws JSONException{
        JSONArray a=object.optJSONArray(key);
        if(a==null){a=new JSONArray();object.put(key,a);}return a;
    }
    static String type(JSONObject item){
        JSONObject model=item.optJSONObject("model");
        if(model!=null)return model.optString("type");
        JSONObject c=item.optJSONObject("connection");
        if(c==null)return "";
        switch(c.optString("type")){
            case "i2c":return "register-bank";case "spi":return "spi-exchange";
            case "uart":return "uart-endpoint";case "rmt":return "rmt-capture";
            case "adc":return "adc-source";case "pwm":return "pwm-monitor";default:return "";
        }
    }
    static List<JSONObject> devices(JSONObject circuit){
        List<JSONObject> list=new ArrayList<>();
        for(String k:new String[]{"components","peripherals"}){
            JSONArray arr=circuit.optJSONArray(k);
            if(arr!=null)for(int i=0;i<arr.length();i++)if(arr.optJSONObject(i)!=null)list.add(arr.optJSONObject(i));
        }
        return list;
    }
    static void remove(JSONObject c,String id)throws JSONException{
        for(String k:new String[]{"components","peripherals"}){
            JSONArray arr=array(c,k);
            for(int i=arr.length()-1;i>=0;i--)if(id.equals(arr.getJSONObject(i).optString("id")))arr.remove(i);
        }
        JSONArray nets=c.optJSONArray("nets");
        if(nets!=null)for(int i=nets.length()-1;i>=0;i--){
            JSONObject net=nets.getJSONObject(i);JSONArray ends=net.getJSONArray("endpoints");
            JSONArray drains=net.optJSONArray("open_drain");
            for(int j=ends.length()-1;j>=0;j--)if(ends.optString(j).startsWith(id+"."))ends.remove(j);
            if(drains!=null)for(int j=drains.length()-1;j>=0;j--)if(drains.optString(j).startsWith(id+"."))drains.remove(j);
            if(ends.length()==0)nets.remove(i);
        }
        JSONArray wires=array(c,"connections");
        for(int i=wires.length()-1;i>=0;i--){
            JSONArray pair=wires.getJSONArray(i);
            if(pair.optString(0).startsWith(id+".")||pair.optString(1).startsWith(id+"."))wires.remove(i);
        }
    }
    static String pinOf(JSONObject c,String id,String terminal){
        JSONArray wires=c.optJSONArray("connections");
        if(wires!=null)for(int i=0;i<wires.length();i++){
            JSONArray p=wires.optJSONArray(i);if(p==null)continue;
            String name=id+"."+terminal;
            String other=name.equals(p.optString(0))?p.optString(1):name.equals(p.optString(1))?p.optString(0):"";
            if(other.startsWith("esp32.GPIO")||other.startsWith("avr.GPIO"))return other.substring(other.indexOf("GPIO")+4);
        }
        JSONArray nets=c.optJSONArray("nets");
        if(nets!=null)for(int i=0;i<nets.length();i++){
            JSONObject net=nets.optJSONObject(i);if(net==null)continue;JSONArray endpoints=net.optJSONArray("endpoints");if(endpoints==null)continue;
            boolean matches=false;String pin="";for(int j=0;j<endpoints.length();j++){String end=endpoints.optString(j);if(end.equals(id+"."+terminal))matches=true;if(end.startsWith("esp32.GPIO")||end.startsWith("avr.GPIO"))pin=end.substring(end.indexOf("GPIO")+4);}
            if(matches)return pin;
        }return "";
    }
    static int first(JSONObject caps,String key,int fallback){
        JSONArray a=caps.optJSONArray(key);return a==null?fallback:a.optInt(0,fallback);
    }
    static JSONObject connection(Entry e,JSONObject caps)throws JSONException{
        JSONObject c=new JSONObject().put("type",e.bus);
        JSONObject routes=caps.optJSONObject("avr_routes");
        JSONArray i2c=routes==null?null:routes.optJSONArray("i2c");
        JSONArray spi=routes==null?null:routes.optJSONArray("spi");
        JSONArray uarts=routes==null?null:routes.optJSONArray("uart");
        JSONArray uart=uarts==null?null:uarts.optJSONArray(0);
        switch(e.bus){
            case "i2c":return c.put("bus",first(caps,"i2c_buses",0)).put("address",e.address).put("sda",i2c==null?8:i2c.getInt(0)).put("scl",i2c==null?9:i2c.getInt(1));
            case "spi":return c.put("host",first(caps,"spi_hosts",2)).put("sclk",spi==null?10:spi.getInt(0)).put("mosi",spi==null?11:spi.getInt(1)).put("miso",spi==null?12:spi.getInt(2)).put("cs",spi==null?13:spi.getInt(3));
            case "uart":return c.put("tx",uart==null?17:uart.getInt(0)).put("rx",uart==null?18:uart.getInt(1)).put("baud",115200);
            case "adc":return c.put("pin",first(caps,"adc_pins",0));
            default:return c.put("pin",4);
        }
    }
}
