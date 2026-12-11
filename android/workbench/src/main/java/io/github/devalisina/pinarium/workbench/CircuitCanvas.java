package io.github.devalisina.pinarium.workbench;

import android.content.Context;
import android.graphics.*;
import android.view.*;
import java.util.*;
import org.json.*;

/** Zoomable schematic. Positions belong to the editor, never to the simulation document. */
final class CircuitCanvas extends View {
    interface Listener {
        void selected(String key);
        void connect(String first,String second);
        void moved(String key,float x,float y);
    }
    static final class Block {
        final String key,title,subtitle;
        final List<String> ports=new ArrayList<>();
        final List<String> labels=new ArrayList<>();
        float x,y,w=170,h;
        Block(String key,String title,String subtitle){this.key=key;this.title=title;this.subtitle=subtitle;}
        Block port(String id,String label){ports.add(id);labels.add(label);return this;}
        RectF bounds(){return new RectF(x,y,x+w,y+h);}
        PointF point(int i){return new PointF(x+(i%2==0?0:w),y+54+(i/2)*30);}
    }
    static final class Wire {
        final String a,b,label;
        int color;
        Wire(String a,String b,String label,int color){this.a=a;this.b=b;this.label=label;this.color=color;}
    }
    static final class Graph {
        final List<Block> blocks=new ArrayList<>();
        final List<Wire> wires=new ArrayList<>();
        final Map<String,String> live=new HashMap<>();
        Block add(String key,String title,String sub){Block b=new Block(key,title,sub);blocks.add(b);return b;}
        void wire(String a,String b,String label,int color){wires.add(new Wire(a,b,label,color));}
    }
    private final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final ScaleGestureDetector pinch;
    private final Listener listener;
    private final float density;
    private Graph graph=new Graph();
    private final Map<String,PointF> anchors=new HashMap<>();
    private final Map<String,Block> owners=new HashMap<>();
    private float scale=1,tx=16,ty=16,lastX,lastY,startX,startY;
    private String selected="",pending="";
    private Block moving;
    private boolean wiring,dragged,multi,editable=true;
    CircuitCanvas(Context c,Listener listener){
        super(c);this.listener=listener;density=c.getResources().getDisplayMetrics().density;
        setBackgroundColor(Color.WHITE);setFocusable(true);
        pinch=new ScaleGestureDetector(c,new ScaleGestureDetector.SimpleOnScaleGestureListener(){
            @Override public boolean onScale(ScaleGestureDetector detector){
                float x=detector.getFocusX()/density,y=detector.getFocusY()/density;
                float next=Math.max(.25f,Math.min(3.5f,scale*detector.getScaleFactor()));
                tx=x-(x-tx)*next/scale;ty=y-(y-ty)*next/scale;scale=next;invalidate();return true;
            }
        });
    }
    void setGraph(Graph g,Map<String,PointF> positions,boolean editable){
        this.graph=g;this.editable=editable;
        float x=24,y=24,rowH=0;int col=0;
        for(Block b:g.blocks){
            b.h=Math.max(76,72+((b.ports.size()+1)/2)*30);
            PointF pos=positions.get(b.key);
            if(pos!=null){b.x=pos.x;b.y=pos.y;}else{b.x=x;b.y=y;}
            rowH=Math.max(rowH,b.h);
            if(++col==3){col=0;x=24;y+=rowH+70;rowH=0;}else{x+=250;}
        }
        if(!editable){wiring=false;pending="";}
        boolean exists=false;for(Block b:g.blocks)exists|=selected.equals(b.key);if(!exists)selected="";
        rebuild();invalidate();
    }
    void setLive(Graph g){
        graph.live.clear();graph.live.putAll(g.live);
        Map<String,Integer> colors=new HashMap<>();
        for(Wire w:g.wires)colors.put(w.a+"\n"+w.b,w.color);
        for(Wire w:graph.wires){Integer color=colors.get(w.a+"\n"+w.b);if(color!=null)w.color=color;}
        invalidate();
    }
    void setWiring(boolean value){wiring=value&&editable;pending="";invalidate();}
    String selection(){return selected;}
    void fit(){
        if(graph.blocks.isEmpty())return;
        float l=Float.MAX_VALUE,t=l,r=-l,b=-l;
        for(Block item:graph.blocks){l=Math.min(l,item.x);t=Math.min(t,item.y);r=Math.max(r,item.x+item.w);b=Math.max(b,item.y+item.h);}
        float w=getWidth()/density,h=getHeight()/density;
        scale=Math.max(.15f,Math.min(1.5f,Math.min((w-32)/Math.max(1,r-l),(h-32)/Math.max(1,b-t))));
        tx=16-l*scale;ty=16-t*scale;invalidate();
    }
    private void rebuild(){
        anchors.clear();owners.clear();
        for(Block b:graph.blocks)for(int i=0;i<b.ports.size();i++){anchors.put(b.ports.get(i),b.point(i));owners.put(b.ports.get(i),b);}
    }
    private void line(Canvas c,float x,float y,float a,float b,int color,float width){
        p.setColor(color);p.setStrokeWidth(width);p.setStyle(Paint.Style.STROKE);c.drawLine(x,y,a,b,p);p.setStyle(Paint.Style.FILL);
    }
    private void text(Canvas c,String s,float x,float y,float size,int color){
        p.setColor(color);p.setTextSize(size);p.setStyle(Paint.Style.FILL);c.drawText(s,x,y,p);
    }
    private String trim(String s,float max,float size){
        p.setTextSize(size);if(p.measureText(s)<=max)return s;
        int n=p.breakText(s,true,Math.max(0,max-12),null);return s.substring(0,n)+"…";
    }
    @Override protected void onDraw(Canvas c){
        super.onDraw(c);c.save();c.scale(density,density);c.translate(tx,ty);c.scale(scale,scale);
        for(Wire w:graph.wires){
            PointF a=anchors.get(w.a),b=anchors.get(w.b);if(a==null||b==null)continue;
            float m=(a.x+b.x)/2;
            line(c,a.x,a.y,m,a.y,w.color,2);line(c,m,a.y,m,b.y,w.color,2);line(c,m,b.y,b.x,b.y,w.color,2);
            if(!w.label.isEmpty()&&scale>=.75f)text(c,w.label,m+4,(a.y+b.y)/2-3,10,w.color);
        }
        for(Block b:graph.blocks){
            p.setColor(0xfff7f7f7);p.setStyle(Paint.Style.FILL);c.drawRect(b.bounds(),p);
            p.setColor(b.key.equals(selected)?0xff1565c0:0xff666666);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(b.key.equals(selected)?2:1);c.drawRect(b.bounds(),p);p.setStyle(Paint.Style.FILL);
            text(c,trim(b.title,b.w-12,14),b.x+6,b.y+18,14,Color.BLACK);
            text(c,trim(b.subtitle,b.w-12,11),b.x+6,b.y+34,11,0xff555555);
            for(int i=0;i<b.ports.size();i++){
                PointF pt=b.point(i);String id=b.ports.get(i);String label=b.labels.get(i);
                p.setColor(id.equals(pending)?0xffef6c00:0xff555555);c.drawCircle(pt.x,pt.y,5,p);
                label=trim(label, b.w/2-14,11);p.setTextSize(11);
                text(c,label,i%2==0?pt.x+9:pt.x-9-p.measureText(label),pt.y+4,11,Color.BLACK);
            }
            String live=graph.live.get(b.key);if(live!=null)text(c,trim(live,b.w-12,11),b.x+6,b.y+b.h-7,11,0xff1565c0);
        }
        c.restore();
        if(wiring)text(c,pending.isEmpty()?"Tap first terminal":"Tap destination terminal",8*density,18*density,12*density,0xffef6c00);
    }
    private String hitPort(float x,float y){
        String found=null;float best=Math.max(12,14/scale);
        for(Map.Entry<String,PointF> e:anchors.entrySet()){
            float d=(float)Math.hypot(x-e.getValue().x,y-e.getValue().y);
            if(d<best){best=d;found=e.getKey();}
        }return found;
    }
    private Block hitBlock(float x,float y){
        for(int i=graph.blocks.size()-1;i>=0;i--){Block b=graph.blocks.get(i);if(b.bounds().contains(x,y))return b;}return null;
    }
    @Override public boolean onTouchEvent(android.view.MotionEvent e){
        pinch.onTouchEvent(e);
        float x=e.getX()/density,y=e.getY()/density;
        switch(e.getActionMasked()){
            case MotionEvent.ACTION_DOWN:
                getParent().requestDisallowInterceptTouchEvent(true);lastX=startX=x;lastY=startY=y;dragged=multi=false;
                moving=editable&&!wiring?hitBlock((x-tx)/scale,(y-ty)/scale):null;return true;
            case MotionEvent.ACTION_POINTER_DOWN:multi=true;moving=null;return true;
            case MotionEvent.ACTION_MOVE:
                if(multi||pinch.isInProgress())return true;
                if(Math.hypot(x-startX,y-startY)>5)dragged=true;
                if(dragged){
                    if(moving!=null){moving.x+=(x-lastX)/scale;moving.y+=(y-lastY)/scale;rebuild();}
                    else{tx+=x-lastX;ty+=y-lastY;}invalidate();
                }
                lastX=x;lastY=y;return true;
            case MotionEvent.ACTION_POINTER_UP:multi=true;return true;
            case MotionEvent.ACTION_UP:
                if(!multi&&!dragged){
                    float wx=(x-tx)/scale,wy=(y-ty)/scale;
                    if(wiring){
                        String port=hitPort(wx,wy);
                        if(port!=null){if(pending.isEmpty())pending=port;else{String first=pending;pending="";if(!first.equals(port))listener.connect(first,port);}}
                        else pending="";
                    }else{
                        Block b=hitBlock(wx,wy);selected=b==null?"":b.key;listener.selected(selected);
                    }
                    performClick();invalidate();
                }else if(moving!=null&&dragged)listener.moved(moving.key,moving.x,moving.y);
                moving=null;getParent().requestDisallowInterceptTouchEvent(false);return true;
            case MotionEvent.ACTION_CANCEL:moving=null;pending="";getParent().requestDisallowInterceptTouchEvent(false);invalidate();return true;
        }
        return true;
    }
    @Override public boolean performClick(){super.performClick();return true;}
}
