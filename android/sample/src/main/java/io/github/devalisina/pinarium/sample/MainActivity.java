package io.github.devalisina.pinarium.sample;

import android.app.Activity;
import android.os.Bundle;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import io.github.devalisina.pinarium.PinariumSession;

public final class MainActivity extends Activity {
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        ScrollView scroll = new ScrollView(this);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        int padding = (int)(24 * getResources().getDisplayMetrics().density);
        layout.setPadding(padding, padding, padding, padding);
        TextView heading = new TextView(this);
        heading.setTextSize(24);
        heading.setText("Pinarium");
        TextView result = new TextView(this);
        result.setTextIsSelectable(true);
        result.setText("Initializing simulation…");
        layout.addView(heading);
        layout.addView(result);
        scroll.addView(layout);
        setContentView(scroll);
        new Thread(() -> {
            String report;
            try (PinariumSession session = PinariumSession.create(
                    "{\"board\":\"esp32-s3\",\"components\":[],\"connections\":[]}")) {
                report = session.capabilities() + "\n\n" + session.snapshot();
            } catch (RuntimeException | LinkageError error) {
                report = error.toString();
            }
            final String text = report;
            runOnUiThread(() -> { if (!isDestroyed()) result.setText(text); });
        }, "pinarium-sample").start();
    }
}
