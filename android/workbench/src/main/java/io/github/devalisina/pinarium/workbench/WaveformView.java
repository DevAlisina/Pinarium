package io.github.devalisina.pinarium.workbench;
import android.content.Context;
import android.graphics.*;
import android.view.View;
import org.json.*;
import java.util.*;

/** Captured digital transitions on a common cycle axis. */
final class WaveformView extends View {
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final JSONObject data,initial;
    private final List<String> names=new ArrayList<>();
    private final Map<String,List<JSONObject>> samples=new HashMap<>();
    private final float density;
    WaveformView(Context context,JSONObject data)throws JSONException{
        super(context);this.data=data;initial=data.getJSONObject("initial");density=getResources().getDisplayMetrics().density;
        Iterator<String> it=initial.keys();while(it.hasNext()){String name=it.next();names.add(name);samples.put(name,new ArrayList<>());}
        JSONArray array=data.getJSONArray("samples");
        for(int i=0;i<array.length();i++){JSONObject event=array.getJSONObject(i);List<JSONObject> row=samples.get(event.getString("net"));if(row!=null)row.add(event);}
        setContentDescription("Captured signal waveforms");
    }
    @Override protected void onMeasure(int w,int h){setMeasuredDimension(MeasureSpec.getSize(w),(int)((Math.max(1,names.size())*58+30)*density));}
    private float y(String level,float top){return top+("high".equals(level)?10:"low".equals(level)?36:23)*density;}
    private int color(String level){return "conflict".equals(level)?0xffd32f2f:"high-z".equals(level)?0xff888888:0xff1976d2;}
    @Override protected void onDraw(Canvas c){
        super.onDraw(c);c.drawColor(Color.WHITE);paint.setTextSize(11*density);paint.setTypeface(Typeface.MONOSPACE);
        long start=data.optLong("start_cycle"),end=Math.max(start+1,data.optLong("end_cycle"));float left=105*density,right=getWidth()-8*density,span=Math.max(1,right-left);
        paint.setColor(Color.DKGRAY);c.drawText("cycle",left,15*density,paint);
        for(int i=0;i<names.size();i++){
            String name=names.get(i);float top=(25+i*58)*density;
            paint.setColor(Color.DKGRAY);String label=name.length()>15?name.substring(0,14)+"…":name;c.drawText(label,4*density,top+24*density,paint);
            String level=initial.optString(name,"high-z");float x=left;
            paint.setStrokeWidth(1.5f*density);
            for(JSONObject event:samples.get(name)){
                float nx=left+span*(float)((event.optLong("cycle")-start)/(double)(end-start));nx=Math.max(x,Math.min(right,nx));
                paint.setColor(color(level));c.drawLine(x,y(level,top),nx,y(level,top),paint);
                String next=event.optString("level");paint.setColor(color(next));c.drawLine(nx,y(level,top),nx,y(next,top),paint);x=nx;level=next;
            }
            paint.setColor(color(level));c.drawLine(x,y(level,top),right,y(level,top),paint);
        }
    }
}
