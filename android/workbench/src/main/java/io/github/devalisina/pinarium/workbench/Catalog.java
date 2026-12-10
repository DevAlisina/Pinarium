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
    private static void digital(String n,String t,String d,String p){entries.put(n,new Entry(n,"",t,0,d,p));}
    private static void peripheral(String n,String b,int a,String d,String p){entries.put(n,new Entry(n,b,"",a,d,p));}
    static {
        digital("led","IN","{}","");
        digital("digital-io","IO","{\"drive\":\"high-z\"}","drive");
        digital("button","OUT","{\"pressed\":false}","pressed");
        digital("hc-sr04","TRIG ECHO","{\"distance_cm\":50}","distance_cm");
        digital("sg90","PWM","{}","");
        digital("tb6612fng","STBY AIN1 AIN2 PWMA BIN1 BIN2 PWMB","{}","");
        digital("rgb-led","R G B","{\"common_anode\":false}","");
        digital("relay","IN","{\"active_low\":false}","");
        digital("active-buzzer","IN","{\"active_low\":false}","");
        digital("passive-buzzer","IN","{}","");
        digital("pir","OUT","{\"detected\":false}","detected");
        digital("reed-switch","OUT","{\"closed\":false}","closed");
        digital("limit-switch","OUT","{\"pressed\":false}","pressed");
        digital("ir-obstacle","OUT","{\"detected\":false}","detected");
        digital("rotary-encoder","A B SW","{\"phase\":0,\"pressed\":false}","phase pressed step");
        digital("seven-segment","A B C D E F G DP","{\"common_anode\":false}","");
        digital("74hc595","SER SRCLK RCLK OE_N SRCLR_N","{}","");
        digital("a4988","STEP DIR ENABLE_N","{}","");
        digital("hd44780","RS E D4 D5 D6 D7","{\"columns\":16,\"rows\":2}","");
        peripheral("register-bank","i2c",0x48,"{\"registers\":{}}","registers");
        peripheral("spi-exchange","spi",0,"{\"response\":[]}","response");
        peripheral("uart-endpoint","uart",0,"{}","send");
        peripheral("rmt-capture","rmt",0,"{}","");
        peripheral("adc-source","adc",0,"{\"raw\":0}","raw");
        peripheral("pwm-monitor","pwm",0,"{}","");
        peripheral("tmp102","i2c",0x48,"{\"temperature_c\":25}","temperature_c");
        peripheral("max30205","i2c",0x48,"{\"temperature_c\":25}","temperature_c");
        peripheral("bmp180","i2c",0x77,"{\"temperature_c\":25,\"pressure_pa\":101325}","temperature_c pressure_pa");
        peripheral("bmp280","i2c",0x76,"{\"raw_temperature\":519888,\"raw_pressure\":415148}","raw_temperature raw_pressure");
        for(String n:new String[]{"aht20","aht21","sht21","htu21d","si7021"})
            peripheral(n,"i2c",n.startsWith("aht")?0x38:0x40,"{\"temperature_c\":25,\"humidity_percent\":50}","temperature_c humidity_percent");
        peripheral("tcs34725","i2c",0x29,"{\"rgbc\":[0,0,0,0]}","rgbc");
        peripheral("adxl345","i2c",0x53,"{\"acceleration_g\":[0,0,1]}","acceleration_g");
        for(String n:new String[]{"pcf8574","pcf8574a","mcp23008","mcp23017"})
            peripheral(n,"i2c",n.equals("pcf8574a")?0x38:0x20,"{\"inputs\":65535}","inputs");
        peripheral("ssd1306","i2c",0x3c,"{}","");
        peripheral("24c02","i2c",0x50,"{\"data\":[]}","");
        peripheral("ws2812","rmt",0,"{\"count\":8}","");
        peripheral("max7219","spi",0,"{}","");
        peripheral("potentiometer","adc",0,"{\"position\":0.5}","position");
        peripheral("photoresistor","adc",0,"{\"light\":0.5}","light");
        peripheral("uart-loopback","uart",0,"{}","");
    }
    static Entry get(String name){return entries.get(name);}
    static String[] names(JSONObject caps){
        ArrayList<String> names=new ArrayList<>();
        for(String key:new String[]{"component_models","peripheral_models"}){
            JSONArray list=caps.optJSONArray(key);
            if(list!=null)for(int i=0;i<list.length();i++)names.add(list.optString(i));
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
            if(other.startsWith("esp32.GPIO"))return other.substring(10);
        }return "";
    }
    static int first(JSONObject caps,String key,int fallback){
        JSONArray a=caps.optJSONArray(key);return a==null?fallback:a.optInt(0,fallback);
    }
    static JSONObject connection(Entry e,JSONObject caps)throws JSONException{
        JSONObject c=new JSONObject().put("type",e.bus);
        switch(e.bus){
            case "i2c":return c.put("bus",first(caps,"i2c_buses",0)).put("address",e.address).put("sda",8).put("scl",9);
            case "spi":return c.put("host",first(caps,"spi_hosts",2)).put("sclk",10).put("mosi",11).put("miso",12).put("cs",13);
            case "uart":return c.put("tx",17).put("rx",18).put("baud",115200);
            case "adc":return c.put("pin",first(caps,"adc_pins",0));
            default:return c.put("pin",4);
        }
    }
}
