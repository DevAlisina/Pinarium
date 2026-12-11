package io.github.devalisina.pinarium.workbench;

import android.content.Context;
import android.graphics.Typeface;
import android.text.InputType;
import android.widget.*;
import java.util.*;
import org.json.*;

/** A typed form for model configuration and bus routing. Arrays and maps use JSON. */
final class JsonFields {
    private interface Reader { Object read() throws JSONException; }
    private final JSONObject base;
    private final Map<String,Reader> readers=new LinkedHashMap<>();
    JsonFields(Context context,LinearLayout form,JSONObject object,JSONObject caps,boolean routing)throws JSONException{
        this(context,form,object,caps,routing,Collections.emptyMap());
    }
    JsonFields(Context context,LinearLayout form,JSONObject object,JSONObject caps,boolean routing,Map<String,List<String>> choices)throws JSONException{
        base=new JSONObject(object.toString());
        if(routing && "spi".equals(object.optString("type"))&&!base.has("miso"))base.put("miso",JSONObject.NULL);
        Iterator<String> keys=base.keys();
        boolean hasFields=false;
        while(keys.hasNext()){
            String key=keys.next();if("type".equals(key))continue;
            hasFields=true;
            Object current=base.get(key);
            TextView title=new TextView(context);title.setText(key);
            form.addView(title);
            List<String> optionsForField=choices.get(key);
            if(current instanceof String&&optionsForField!=null&&!optionsForField.isEmpty()){
                ArrayList<String> options=new ArrayList<>(optionsForField);String selected=current.toString();
                if(!options.contains(selected))options.add(selected);
                Spinner spinner=new Spinner(context);ArrayAdapter<String> adapter=new ArrayAdapter<>(context,android.R.layout.simple_spinner_item,options);
                adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);spinner.setAdapter(adapter);spinner.setSelection(options.indexOf(selected));form.addView(spinner);
                readers.put(key,()->spinner.getSelectedItem().toString());continue;
            }
            String choicesKey=routing?choicesKey(base.optString("type"),key):null;
            if(choicesKey!=null){
                JSONArray values=caps.optJSONArray(choicesKey);
                if(values!=null&&values.length()>0){
                    ArrayList<String> options=new ArrayList<>();if("miso".equals(key))options.add("None");
                    for(int i=0;i<values.length();i++)options.add(values.getString(i));
                    String selected=current==JSONObject.NULL?"None":current.toString();
                    if(!options.contains(selected))options.add(selected);
                    Spinner spinner=new Spinner(context);
                    ArrayAdapter<String> adapter=new ArrayAdapter<>(context,android.R.layout.simple_spinner_item,options);
                    adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
                    spinner.setAdapter(adapter);spinner.setSelection(options.indexOf(selected));form.addView(spinner);
                    readers.put(key,()->{String value=spinner.getSelectedItem().toString();return "None".equals(value)?JSONObject.NULL:Integer.parseInt(value);});
                    continue;
                }
            }
            if(current instanceof Boolean){
                CheckBox box=new CheckBox(context);box.setText("Enabled");box.setChecked((Boolean)current);form.addView(box);
                readers.put(key,box::isChecked);continue;
            }
            EditText input=new EditText(context);
            boolean address=routing&&"address".equals(key)&&current instanceof Number;
            if(address)input.setText(String.format(Locale.ROOT,"0x%02X",((Number)current).intValue()));
            else input.setText(current instanceof String?JSONObject.quote((String)current):current.toString());
            input.setTypeface(Typeface.MONOSPACE);
            boolean complex=current instanceof JSONObject||current instanceof JSONArray;
            input.setInputType(current instanceof Number&&!address?InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_SIGNED|InputType.TYPE_NUMBER_FLAG_DECIMAL:InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS|(complex?InputType.TYPE_TEXT_FLAG_MULTI_LINE:0));
            input.setSingleLine(!complex);form.addView(input);
            readers.put(key,()->{
                String text=input.getText().toString().trim();
                if(address){return text.startsWith("0x")||text.startsWith("0X")?Integer.parseInt(text.substring(2),16):Integer.parseInt(text);}
                if(text.isEmpty())throw new JSONException("Enter "+key);
                JSONTokener tokener=new JSONTokener(text);Object value=tokener.nextValue();
                if(tokener.nextClean()!=0)throw new JSONException("Invalid JSON for "+key);
                if(current instanceof Number&&!(value instanceof Number))throw new JSONException(key+" must be numeric");
                if(current instanceof JSONObject&&!(value instanceof JSONObject))throw new JSONException(key+" must be an object");
                if(current instanceof JSONArray&&!(value instanceof JSONArray))throw new JSONException(key+" must be an array");
                return value;
            });
        }
        if(!hasFields){TextView empty=new TextView(context);empty.setText("No configurable fields");form.addView(empty);}
    }
    private static String choicesKey(String bus,String key){
        switch(key){
            case "bus":return "i2c_buses";case "host":return "spi_hosts";
            case "pin":return "adc".equals(bus)?"adc_pins":"gpio_output_pins";
            case "rx":case "miso":return "gpio_pins";
            case "sda":case "scl":case "sclk":case "mosi":case "cs":case "tx":return "gpio_output_pins";
            default:return null;
        }
    }
    JSONObject value()throws JSONException{
        JSONObject result=new JSONObject(base.toString());
        for(Map.Entry<String,Reader> entry:readers.entrySet())result.put(entry.getKey(),entry.getValue().read());
        return result;
    }
}
