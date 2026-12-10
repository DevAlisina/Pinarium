package io.github.devalisina.pinarium.workbench;

import android.content.Context;
import android.graphics.*;
import android.view.View;
import org.json.*;

/** Compact visual inspection of the selected component's native snapshot. */
final class DevicePreview extends View {
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private JSONObject state;
    private String type="";
    private Bitmap oled;
    private long version=Long.MIN_VALUE;
    DevicePreview(Context context){super(context);setContentDescription("Component preview");}
    void show(String model,JSONObject value){
        if(!type.equals(model)){oled=null;version=Long.MIN_VALUE;}
        type=model;state=value;
        if(value!=null && isDisplay(type)){
            int w=value.optInt("width"),h=value.optInt("height");
            JSONArray pixels=value.optJSONArray("pixels");long v=value.optLong("version");
            if(pixels!=null&&w>0&&h>0&&w<=480&&h<=480&&pixels.length()==w*h&&(oled==null||v!=version)){
                int[] colors=new int[w*h];
                for(int i=0;i<colors.length;i++){int p=pixels.optInt(i);colors[i]=Color.rgb(((p>>11)&31)*255/31,((p>>5)&63)*255/63,(p&31)*255/31);}
                oled=Bitmap.createBitmap(colors,w,h,Bitmap.Config.ARGB_8888);version=v;
            }
        }
        invalidate();
    }
    private static boolean isDisplay(String type){return "ssd1306".equals(type)||"st7789".equals(type)||"ili9341".equals(type);}
    private void text(Canvas c,String s,float x,float y,float size,int color){
        paint.setColor(color);paint.setTextSize(size);paint.setTypeface(Typeface.MONOSPACE);c.drawText(s,x,y,paint);
    }
    private static int rgb(JSONArray a){
        if(a==null)return Color.DKGRAY;
        return Color.rgb(a.optInt(0)&255,a.optInt(1)&255,a.optInt(2)&255);
    }
    @Override protected void onDraw(Canvas c){
        super.onDraw(c);float w=getWidth(),h=getHeight();c.drawColor(0xffeeeeee);
        if(state==null){text(c,"No component selected",12,h/2,Math.min(24,w/18),Color.DKGRAY);return;}
        if(isDisplay(type)&&oled!=null){
            c.drawColor(Color.BLACK);float scale=Math.min(w/oled.getWidth(),h/oled.getHeight());
            float dw=oled.getWidth()*scale,dh=oled.getHeight()*scale;paint.setFilterBitmap(false);
            c.drawBitmap(oled,null,new RectF((w-dw)/2,(h-dh)/2,(w+dw)/2,(h+dh)/2),paint);return;
        }
        if("hd44780".equals(type)){
            c.drawColor(0xff25482e);JSONArray lines=state.optJSONArray("lines");
            if(state.optBoolean("display_on")&&lines!=null){
                int count=Math.max(1,lines.length()),cols=Math.max(1,state.optInt("columns",16));
                float size=Math.min((w-20)/(cols*0.65f),(h-12)/count*0.8f);
                for(int i=0;i<lines.length();i++)text(c,lines.optString(i),10,12+size+i*(h-12)/count,size,0xffb6f2ad);
            }return;
        }
        if("rgb-led".equals(type)||"led".equals(type)||"relay".equals(type)||"active-buzzer".equals(type)||"passive-buzzer".equals(type)){
            boolean on=state.optBoolean("on")||state.optBoolean("energized")||state.optBoolean("sounding");
            paint.setColor("rgb-led".equals(type)?rgb(state.optJSONArray("rgb")):on?0xff28a745:0xff555555);
            c.drawCircle(w/2,h*0.43f,Math.min(w,h)*0.28f,paint);
            text(c,type,12,h-10,Math.min(22,h/7),Color.DKGRAY);return;
        }
        if("ws2812".equals(type)){
            JSONArray leds=state.optJSONArray("rgb");if(leds==null)return;
            int columns=Math.max(1,(int)(w/24)),rows=Math.max(1,(leds.length()+columns-1)/columns);
            float cell=Math.min(w/columns,h/rows);
            for(int i=0;i<leds.length();i++){paint.setColor(rgb(leds.optJSONArray(i)));c.drawCircle((i%columns+0.5f)*cell,(i/columns+0.5f)*cell,cell*0.4f,paint);}return;
        }
        if("seven-segment".equals(type)){
            JSONArray s=state.optJSONArray("segments");if(s==null)return;
            float x=w/2,y=h/2,k=Math.min(w,h)/4;
            float[][] segments={{-1,-1.5f,1,-1.5f},{1,-1.5f,1,0},{1,0,1,1.5f},{-1,1.5f,1,1.5f},{-1,0,-1,1.5f},{-1,-1.5f,-1,0},{-1,0,1,0}};
            paint.setStrokeWidth(k*0.2f);paint.setStrokeCap(Paint.Cap.ROUND);
            for(int i=0;i<7;i++){paint.setColor(s.optBoolean(i)?0xffb51f29:0xffbcbcbc);float[] z=segments[i];c.drawLine(x+z[0]*k,y+z[1]*k,x+z[2]*k,y+z[3]*k,paint);}
            paint.setColor(s.optBoolean(7)?0xffb51f29:0xffbcbcbc);c.drawCircle(x+1.5f*k,y+1.5f*k,k*0.12f,paint);return;
        }
        if("sg90".equals(type)){
            double angle=state.optDouble("angle_deg",Double.NaN);
            float radius=Math.min(w,h)*0.38f;paint.setColor(Color.GRAY);paint.setStyle(Paint.Style.STROKE);paint.setStrokeWidth(3);
            c.drawArc(w/2-radius,h*0.75f-radius,w/2+radius,h*0.75f+radius,180,180,false,paint);paint.setStyle(Paint.Style.FILL);
            if(!Double.isNaN(angle)){double r=Math.toRadians(180+angle);paint.setColor(0xff1565c0);paint.setStrokeWidth(6);c.drawLine(w/2,h*0.75f,w/2+(float)Math.cos(r)*radius,h*0.75f+(float)Math.sin(r)*radius,paint);text(c,String.format(java.util.Locale.ROOT,"%.1f°",angle),10,h-10,22,Color.DKGRAY);}return;
        }
        if("max7219".equals(type)){
            JSONArray digits=state.optJSONArray("digits");if(digits!=null){
                float cell=Math.min(w/10,h/10);float x=(w-8*cell)/2,y=(h-8*cell)/2;
                if(!state.optBoolean("shutdown"))for(int row=0;row<8;row++)for(int col=0;col<8;col++){
                    boolean lit=state.optBoolean("display_test")||(digits.optInt(row)&(1<<(7-col)))!=0;
                    paint.setColor(lit?0xffd32f2f:0xff444444);c.drawCircle(x+(col+0.5f)*cell,y+(row+0.5f)*cell,cell*0.4f,paint);}
                return;
            }
        }
        // All remaining components expose their exact values in the detail view.
        text(c,type,12,h/2,Math.min(24,w/18),Color.DKGRAY);
    }
}
