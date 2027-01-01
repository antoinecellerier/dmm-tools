package io.github.antoinecellerier.dmmtools;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/**
 * What the system starts for a USB device it offered the application for.
 * It opens the application as the launcher does, unless the window floats:
 * that stays as it is, and its session finds the device it may now open.
 * In a task of its own (taskAffinity), as starting anything in the
 * application's would bring the whole window back.
 */
public class CableActivity extends Activity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (!MainActivity.takeCableFloating()) {
            startActivity(new Intent(this, PermissionActivity.class)
                    .setAction(getIntent().getAction())
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        }
        finish();
    }
}
