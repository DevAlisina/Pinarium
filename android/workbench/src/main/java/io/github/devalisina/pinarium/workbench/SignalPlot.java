package io.github.devalisina.pinarium.workbench;

import android.content.Context;
import android.graphics.*;
import android.view.View;
import java.util.*;
import org.json.*;

/** Bounded history of a selected scalar at published virtual-time snapshots. */
final class SignalPlot extends View {
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final ArrayDeque<double[]> samples=new ArrayDeque<>();
    private String path="";
    private double last=Double.NEGATIVE_INFINITY;
    SignalPlot(Context c){super(c);setBackgroundColor(Color.WHITE);}
    String selection(){return path;}
    void select(String key){path=key;clear();}
    void clear(){samples.clear();last=Double.NEGATIVE_INFINITY;invalidate();}
    static Map<String,Double> values(JSONObject snapshot){
        Map<String,Double> values=new TreeMap<>();
        for(String group:new String[]{"components","peripherals","physical"})collect(snapshot.optJSONObject(group),group,values,0);
        return values;
    }
    private static void collect(JSONObject o,String path,Map<String,Double> result,int depth){
        if(o==null||depth>5)return;
        Iterator<String> keys=o.keys();
        while(keys.hasNext()){
            String key=keys.next();Object v=o.opt(key);String full=path+" / "+key;
            if(v instanceof Number){double n=((Number)v).doubleValue();if(!Double.isNaN(n)&&!Double.isInfinite(n))result.put(full,n);}
            else if(v instanceof JSONObject)collect((JSONObject)v,full,result,depth+1);
        }
    }
    void record(JSONObject snapshot,double hz){
        if(path.isEmpty()||hz<=0)return;
        double time=snapshot.optDouble("cycle",Double.NaN)/hz;if(Double.isNaN(time))return;
        if(time<last)clear();if(time==last)return;
        Double value=values(snapshot).get(path);if(value==null)return;
        last=time;if(samples.size()==1024)samples.removeFirst();samples.addLast(new double[]{time,value});invalidate();
    }
    private void text(Canvas c,String s,float x,float y,float size){paint.setColor(Color.DKGRAY);paint.setTextSize(size);paint.setStyle(Paint.Style.FILL);c.drawText(s,x,y,paint);}
    private void line(Canvas c,float x,float y,float u,float v,int color,float width){paint.setColor(color);paint.setStrokeWidth(width);c.drawLine(x,y,u,v,paint);}
    @Override protected void onDraw(Canvas c){
        super.onDraw(c);float d=getResources().getDisplayMetrics().density;float l=72*d,r=getWidth()-12*d,t=42*d,b=getHeight()-36*d;
        if(r<=l||b<=t)return;
        text(c,path.isEmpty()?"Choose a signal":path,8*d,20*d,12*d);
        if(samples.isEmpty()){text(c,"No samples",l,t+18*d,12*d);return;}
        double min=Double.POSITIVE_INFINITY,max=Double.NEGATIVE_INFINITY;
        for(double[] s:samples){min=Math.min(min,s[1]);max=Math.max(max,s[1]);}
        if(max==min){double pad=Math.max(0.01,Math.abs(min)*0.05);min-=pad;max+=pad;}
        double start=samples.peekFirst()[0],end=samples.peekLast()[0],span=Math.max(1e-9,end-start);
        for(int i=0;i<=4;i++){float y=t+(b-t)*i/4;line(c,l,y,r,y,0xffdddddd,d);text(c,String.format(Locale.ROOT,"%.4g",max-(max-min)*i/4),4*d,y+4*d,11*d);}
        float px=0,py=0;boolean first=true;
        for(double[] s:samples){float x=l+(float)((s[0]-start)/span)*(r-l),y=b-(float)((s[1]-min)/(max-min))*(b-t);
            if(!first)line(c,px,py,x,y,0xff1565c0,2*d);else{paint.setColor(0xff1565c0);c.drawCircle(x,y,3*d,paint);}
            first=false;px=x;py=y;
        }
        text(c,String.format(Locale.ROOT,"%.4g s",start),l,b+18*d,11*d);
        String endLabel=String.format(Locale.ROOT,"%.4g s",end);paint.setTextSize(11*d);text(c,endLabel,r-paint.measureText(endLabel),b+18*d,11*d);
    }
}
